//! Stock adjustments and physical inventory counts.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::audit;
use crate::auth::CurrentUser;
use crate::common::{self, opt, paged, ListParams, Page};
use crate::docs;
use crate::error::{validation, AppError, AppResult};
use crate::inventory::{self, OutRequest, Posting};
use crate::seq;

pub const REASONS: &[&str] = &["DAMAGED", "EXPIRED", "LOST", "FOUND", "CORRECTION", "COUNT", "OTHER"];

#[derive(Deserialize)]
pub struct AdjustmentLine {
    pub product_id: Uuid,
    pub location_id: Option<Uuid>,
    pub lot_id: Option<Uuid>,
    /// signed: positive adds stock, negative removes it
    pub quantity_change: Decimal,
    pub unit_cost: Option<Decimal>,
    pub notes: Option<String>,
}

#[derive(Deserialize)]
pub struct AdjustmentInput {
    pub id: Option<Uuid>,
    pub request_id: Option<Uuid>,
    pub adjustment_date: NaiveDate,
    pub warehouse_id: Uuid,
    pub reason_code: String,
    pub notes: Option<String>,
    pub items: Vec<AdjustmentLine>,
}

pub async fn save(pool: &PgPool, user: &CurrentUser, input: AdjustmentInput) -> AppResult<Uuid> {
    let mut tx = pool.begin().await?;
    let id = save_tx(&mut tx, user, &input, None).await?;
    tx.commit().await?;
    Ok(id)
}

async fn save_tx(tx: &mut PgConnection, user: &CurrentUser, input: &AdjustmentInput, count_id: Option<Uuid>) -> AppResult<Uuid> {
    if input.id.is_none() {
        if let Some(id) = docs::existing_by_request(tx, "stock_adjustments", input.request_id).await? {
            return Ok(id);
        }
    }
    docs::non_empty(&input.items)?;
    let reason = input.reason_code.to_uppercase();
    if !REASONS.contains(&reason.as_str()) {
        return Err(validation("Invalid adjustment reason"));
    }
    if reason == "COUNT" && count_id.is_none() {
        return Err(validation("Reason COUNT is reserved for inventory counts"));
    }
    if input.notes.as_deref().map(str::trim).unwrap_or("").is_empty() && count_id.is_none() {
        return Err(validation("Explain the adjustment in the notes"));
    }
    docs::ensure_active_warehouse(tx, input.warehouse_id).await?;
    let default_loc = inventory::default_location(tx, input.warehouse_id).await?;
    for (i, l) in input.items.iter().enumerate() {
        let (sku, _, _) = docs::ensure_active_product(tx, l.product_id).await?;
        if l.quantity_change.is_zero() {
            return Err(validation(format!("Line {} ({sku}): quantity change cannot be zero", i + 1)));
        }
        if l.unit_cost.is_some_and(|c| c < Decimal::ZERO) {
            return Err(validation(format!("Line {} ({sku}): unit cost cannot be negative", i + 1)));
        }
        inventory::ensure_location(tx, input.warehouse_id, l.location_id.unwrap_or(default_loc)).await?;
    }
    let id = match input.id {
        Some(id) => {
            docs::require_draft(tx, "stock_adjustments", id).await?;
            sqlx::query("UPDATE stock_adjustments SET adjustment_date=$2, warehouse_id=$3, reason_code=$4, notes=$5, updated_at=now() WHERE id=$1")
                .bind(id).bind(input.adjustment_date).bind(input.warehouse_id).bind(&reason).bind(opt(&input.notes)).execute(&mut *tx).await?;
            sqlx::query("DELETE FROM stock_adjustment_items WHERE stock_adjustment_id = $1").bind(id).execute(&mut *tx).await?;
            id
        }
        None => {
            let no = seq::next_no(tx, "ADJ", input.adjustment_date).await?;
            sqlx::query_scalar(
                "INSERT INTO stock_adjustments (adjustment_no, adjustment_date, warehouse_id, reason_code, notes, inventory_count_id, request_id, created_by)
                 VALUES ($1,$2,$3,$4,$5,$6,$7,$8) RETURNING id")
                .bind(no).bind(input.adjustment_date).bind(input.warehouse_id).bind(&reason).bind(opt(&input.notes))
                .bind(count_id).bind(input.request_id).bind(user.id).fetch_one(&mut *tx).await?
        }
    };
    for (i, l) in input.items.iter().enumerate() {
        sqlx::query("INSERT INTO stock_adjustment_items (stock_adjustment_id, line_no, product_id, location_id, lot_id, quantity_change, unit_cost, notes)
                     VALUES ($1,$2,$3,$4,$5,$6,$7,$8)")
            .bind(id).bind(i as i32 + 1).bind(l.product_id).bind(l.location_id.unwrap_or(default_loc)).bind(l.lot_id)
            .bind(l.quantity_change).bind(l.unit_cost).bind(opt(&l.notes)).execute(&mut *tx).await?;
    }
    audit::log(tx, Some(user.id), if input.id.is_some() { "UPDATE" } else { "CREATE" }, "stock_adjustment", Some(id.to_string()), json!({"reason": reason})).await?;
    Ok(id)
}

pub async fn post(pool: &PgPool, user: &CurrentUser, id: Uuid) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    post_tx(&mut tx, user, id).await?;
    tx.commit().await?;
    Ok(())
}

async fn post_tx(tx: &mut PgConnection, user: &CurrentUser, id: Uuid) -> AppResult<()> {
    match docs::lock_status(tx, "stock_adjustments", id).await?.as_str() {
        "POSTED" => return Ok(()),
        "CANCELLED" => return Err(AppError::Conflict("The adjustment is cancelled".into())),
        _ => {}
    }
    let (no, date, warehouse_id, reason, is_count): (String, NaiveDate, Uuid, String, bool) = sqlx::query_as(
        "SELECT adjustment_no, adjustment_date, warehouse_id, reason_code, inventory_count_id IS NOT NULL FROM stock_adjustments WHERE id = $1")
        .bind(id).fetch_one(&mut *tx).await?;
    #[allow(clippy::type_complexity)]
    let lines: Vec<(i32, Uuid, Uuid, Option<Uuid>, Decimal, Option<Decimal>)> = sqlx::query_as(
        "SELECT line_no, product_id, location_id, lot_id, quantity_change, unit_cost FROM stock_adjustment_items WHERE stock_adjustment_id = $1 ORDER BY line_no")
        .bind(id).fetch_all(&mut *tx).await?;
    docs::non_empty(&lines)?;
    inventory::lock_products(tx, &lines.iter().map(|l| l.1).collect::<Vec<_>>()).await?;
    let allow_negative = inventory::negative_allowed(tx, user).await?;
    let txn_type = if is_count { "COUNT" } else { "ADJUSTMENT" };
    let posting = Posting { txn_date: date, reference_type: "STOCK_ADJUSTMENT", reference_id: id, reference_no: &no, user_id: Some(user.id) };
    for (line_no, product_id, location_id, lot_id, change, unit_cost) in &lines {
        if *change > Decimal::ZERO {
            let (lot, cost) = match lot_id {
                Some(lot) => {
                    let c: Decimal = sqlx::query_scalar("SELECT unit_cost FROM inventory_lots WHERE id = $1 AND product_id = $2")
                        .bind(lot).bind(product_id).fetch_optional(&mut *tx).await?
                        .ok_or_else(|| validation(format!("Line {line_no}: lot does not belong to the product")))?;
                    (*lot, c)
                }
                None => {
                    let cost = match unit_cost {
                        Some(c) => *c,
                        None => sqlx::query_scalar("SELECT cost_price FROM products WHERE id = $1").bind(product_id).fetch_one(&mut *tx).await?,
                    };
                    let lot_no = format!("{no}-{line_no}");
                    (inventory::upsert_lot(tx, *product_id, &lot_no, None, cost, *change, "STOCK_ADJUSTMENT", id).await?, cost)
                }
            };
            inventory::apply(tx, &posting, txn_type, *product_id, warehouse_id, *location_id, lot, *change, cost, Some(&reason)).await?;
        } else if is_count {
            // counts remove from the exact counted lot/location
            let lot = lot_id.ok_or_else(|| validation("Count line without lot cannot reduce stock"))?;
            let cost: Decimal = sqlx::query_scalar("SELECT unit_cost FROM inventory_lots WHERE id = $1").bind(lot).fetch_one(&mut *tx).await?;
            inventory::apply(tx, &posting, txn_type, *product_id, warehouse_id, *location_id, lot, *change, cost, Some(&reason)).await?;
        } else {
            let req = OutRequest { product_id: *product_id, warehouse_id, location_id: Some(*location_id), lot_id: *lot_id, quantity: -*change, allow_negative };
            inventory::remove(tx, &posting, txn_type, &req, Some(&reason)).await?;
        }
    }
    sqlx::query("UPDATE stock_adjustments SET status='POSTED', posted_by=$2, posted_at=now(), updated_at=now() WHERE id=$1")
        .bind(id).bind(user.id).execute(&mut *tx).await?;
    audit::log(tx, Some(user.id), "POST", "stock_adjustment", Some(id.to_string()), json!({"adjustment_no": no, "reason": reason})).await?;
    Ok(())
}

pub async fn cancel(pool: &PgPool, user: &CurrentUser, id: Uuid) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    docs::require_draft(&mut tx, "stock_adjustments", id).await?;
    sqlx::query("UPDATE stock_adjustments SET status='CANCELLED', updated_at=now() WHERE id=$1").bind(id).execute(&mut *tx).await?;
    audit::log(&mut tx, Some(user.id), "CANCEL", "stock_adjustment", Some(id.to_string()), json!({})).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn get(pool: &PgPool, id: Uuid) -> AppResult<Value> {
    let header = common::one_json(pool,
        "SELECT a.*, w.code AS warehouse_code, w.name AS warehouse_name, c.count_no, cu.full_name AS created_by_name, pu.full_name AS posted_by_name
         FROM stock_adjustments a JOIN warehouses w ON w.id = a.warehouse_id LEFT JOIN inventory_counts c ON c.id = a.inventory_count_id
         LEFT JOIN users cu ON cu.id = a.created_by LEFT JOIN users pu ON pu.id = a.posted_by WHERE a.id = $1", id)
        .await?.ok_or_else(|| AppError::NotFound("Stock adjustment".into()))?;
    let items = common::list_json(pool,
        "SELECT i.*, p.sku, p.name AS product_name, p.uom, l.code AS location_code, lt.lot_number
         FROM stock_adjustment_items i JOIN products p ON p.id = i.product_id JOIN warehouse_locations l ON l.id = i.location_id
         LEFT JOIN inventory_lots lt ON lt.id = i.lot_id WHERE i.stock_adjustment_id = $1 ORDER BY i.line_no", id).await?;
    Ok(json!({"header": header, "items": items}))
}

pub async fn list(pool: &PgPool, p: &ListParams) -> AppResult<Page> {
    let p2 = p.clone();
    let pattern = p.search_pattern();
    paged(pool,
        "a.id, a.adjustment_no, a.adjustment_date, a.status, a.reason_code, a.notes, w.code AS warehouse_code, a.posted_at,
         (SELECT count(*) FROM stock_adjustment_items i WHERE i.stock_adjustment_id = a.id) AS line_count,
         (SELECT COALESCE(sum(i.quantity_change),0) FROM stock_adjustment_items i WHERE i.stock_adjustment_id = a.id) AS net_change",
        |q| {
            q.push("FROM stock_adjustments a JOIN warehouses w ON w.id = a.warehouse_id WHERE true");
            if let Some(pat) = &pattern { q.push(" AND (a.adjustment_no ILIKE ").push_bind(pat.clone()).push(" OR a.notes ILIKE ").push_bind(pat.clone()).push(")"); }
            if let Some(s) = &p2.status { q.push(" AND a.status = ").push_bind(s.clone()); }
            if let Some(w) = p2.warehouse_id { q.push(" AND a.warehouse_id = ").push_bind(w); }
            if let Some(d) = p2.date_from { q.push(" AND a.adjustment_date >= ").push_bind(d); }
            if let Some(d) = p2.date_to { q.push(" AND a.adjustment_date <= ").push_bind(d); }
        },
        &p.order_by(&[("adjustment_no", "a.adjustment_no"), ("adjustment_date", "a.adjustment_date"), ("status", "a.status"), ("reason_code", "a.reason_code")], "a.adjustment_date DESC, a.adjustment_no DESC"),
        p).await
}

// ================================================================== inventory counts

#[derive(Deserialize)]
pub struct CountCreate {
    pub count_date: NaiveDate,
    pub warehouse_id: Uuid,
    pub location_id: Option<Uuid>,
    pub category_id: Option<Uuid>,
    pub notes: Option<String>,
}

/// Starts a count: snapshots the current system quantity of every non-zero balance in scope.
pub async fn count_create(pool: &PgPool, user: &CurrentUser, input: CountCreate) -> AppResult<Uuid> {
    let mut tx = pool.begin().await?;
    docs::ensure_active_warehouse(&mut tx, input.warehouse_id).await?;
    if let Some(l) = input.location_id {
        inventory::ensure_location(&mut tx, input.warehouse_id, l).await?;
    }
    let no = seq::next_no(&mut tx, "CNT", input.count_date).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO inventory_counts (count_no, count_date, warehouse_id, location_id, notes, created_by) VALUES ($1,$2,$3,$4,$5,$6) RETURNING id")
        .bind(&no).bind(input.count_date).bind(input.warehouse_id).bind(input.location_id).bind(opt(&input.notes)).bind(user.id)
        .fetch_one(&mut *tx).await?;
    let n = sqlx::query(
        "INSERT INTO inventory_count_items (inventory_count_id, product_id, location_id, lot_id, system_quantity)
         SELECT $1, b.product_id, b.location_id, b.lot_id, b.quantity FROM inventory_balances b JOIN products p ON p.id = b.product_id
         WHERE b.warehouse_id = $2 AND b.quantity <> 0 AND ($3::uuid IS NULL OR b.location_id = $3) AND ($4::uuid IS NULL OR p.category_id = $4)")
        .bind(id).bind(input.warehouse_id).bind(input.location_id).bind(input.category_id).execute(&mut *tx).await?.rows_affected();
    audit::log(&mut tx, Some(user.id), "CREATE", "inventory_count", Some(id.to_string()), json!({"count_no": no, "lines": n})).await?;
    tx.commit().await?;
    Ok(id)
}

#[derive(Deserialize)]
pub struct CountEntry {
    /// existing line; None adds a line for stock the system does not know about
    pub id: Option<Uuid>,
    pub product_id: Option<Uuid>,
    pub location_id: Option<Uuid>,
    pub lot_id: Option<Uuid>,
    pub counted_quantity: Option<Decimal>,
    pub unit_cost: Option<Decimal>,
    pub notes: Option<String>,
}

pub async fn count_record(pool: &PgPool, user: &CurrentUser, count_id: Uuid, entries: Vec<CountEntry>) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    let status = docs::lock_status(&mut tx, "inventory_counts", count_id).await?;
    if status != "IN_PROGRESS" {
        return Err(AppError::Conflict(format!("The count is {status}")));
    }
    let warehouse_id: Uuid = sqlx::query_scalar("SELECT warehouse_id FROM inventory_counts WHERE id = $1").bind(count_id).fetch_one(&mut *tx).await?;
    for e in &entries {
        if e.counted_quantity.is_some_and(|q| q < Decimal::ZERO) {
            return Err(validation("Counted quantity cannot be negative"));
        }
        match e.id {
            Some(line) => {
                let n = sqlx::query("UPDATE inventory_count_items SET counted_quantity = $3, notes = $4 WHERE id = $1 AND inventory_count_id = $2")
                    .bind(line).bind(count_id).bind(e.counted_quantity).bind(opt(&e.notes)).execute(&mut *tx).await?.rows_affected();
                if n == 0 {
                    return Err(AppError::NotFound("Count line".into()));
                }
            }
            None => {
                let product_id = e.product_id.ok_or_else(|| validation("Product is required"))?;
                docs::ensure_active_product(&mut tx, product_id).await?;
                let location_id = match e.location_id {
                    Some(l) => l,
                    None => inventory::default_location(&mut tx, warehouse_id).await?,
                };
                inventory::ensure_location(&mut tx, warehouse_id, location_id).await?;
                sqlx::query(
                    "INSERT INTO inventory_count_items (inventory_count_id, product_id, location_id, lot_id, system_quantity, counted_quantity, unit_cost, notes)
                     VALUES ($1,$2,$3,$4, COALESCE((SELECT quantity FROM inventory_balances WHERE product_id=$2 AND location_id=$3 AND lot_id=$4),0), $5,$6,$7)
                     ON CONFLICT (inventory_count_id, product_id, location_id, lot_id) DO UPDATE SET counted_quantity = EXCLUDED.counted_quantity,
                       unit_cost = EXCLUDED.unit_cost, notes = EXCLUDED.notes")
                    .bind(count_id).bind(product_id).bind(location_id).bind(e.lot_id).bind(e.counted_quantity).bind(e.unit_cost).bind(opt(&e.notes))
                    .execute(&mut *tx).await?;
            }
        }
    }
    sqlx::query("UPDATE inventory_counts SET updated_at = now() WHERE id = $1").bind(count_id).execute(&mut *tx).await?;
    audit::log(&mut tx, Some(user.id), "RECORD", "inventory_count", Some(count_id.to_string()), json!({"entries": entries.len()})).await?;
    tx.commit().await?;
    Ok(())
}

/// Reconciles the count: compares counted quantities with the balance *at posting time*
/// (so movements made during counting are respected), creates a COUNT adjustment for the
/// differences and posts it — all in one transaction. Uncounted lines are ignored.
pub async fn count_post(pool: &PgPool, user: &CurrentUser, count_id: Uuid) -> AppResult<Option<Uuid>> {
    let mut tx = pool.begin().await?;
    match docs::lock_status(&mut tx, "inventory_counts", count_id).await?.as_str() {
        "POSTED" => {
            return Ok(sqlx::query_scalar("SELECT adjustment_id FROM inventory_counts WHERE id = $1").bind(count_id).fetch_one(&mut *tx).await?);
        }
        "CANCELLED" => return Err(AppError::Conflict("The count is cancelled".into())),
        _ => {}
    }
    let (no, date, warehouse_id): (String, NaiveDate, Uuid) =
        sqlx::query_as("SELECT count_no, count_date, warehouse_id FROM inventory_counts WHERE id = $1").bind(count_id).fetch_one(&mut *tx).await?;
    let items: Vec<(Uuid, Uuid, Option<Uuid>, Decimal, Option<Decimal>)> = sqlx::query_as(
        "SELECT product_id, location_id, lot_id, counted_quantity, unit_cost FROM inventory_count_items
         WHERE inventory_count_id = $1 AND counted_quantity IS NOT NULL ORDER BY product_id, location_id")
        .bind(count_id).fetch_all(&mut *tx).await?;
    inventory::lock_products(&mut tx, &items.iter().map(|i| i.0).collect::<Vec<_>>()).await?;
    let mut lines = Vec::new();
    for (product_id, location_id, lot_id, counted, unit_cost) in items {
        let current: Decimal = match lot_id {
            Some(lot) => sqlx::query_scalar("SELECT quantity FROM inventory_balances WHERE product_id=$1 AND location_id=$2 AND lot_id=$3 FOR UPDATE")
                .bind(product_id).bind(location_id).bind(lot).fetch_optional(&mut *tx).await?.unwrap_or_default(),
            None => Decimal::ZERO,
        };
        let diff = counted - current;
        if !diff.is_zero() {
            lines.push(AdjustmentLine { product_id, location_id: Some(location_id), lot_id, quantity_change: diff, unit_cost, notes: None });
        }
    }
    let adjustment_id = if lines.is_empty() {
        None
    } else {
        let input = AdjustmentInput {
            id: None, request_id: None, adjustment_date: date, warehouse_id, reason_code: "COUNT".into(),
            notes: Some(format!("Variance from inventory count {no}")), items: lines,
        };
        let adj = save_tx(&mut tx, user, &input, Some(count_id)).await?;
        post_tx(&mut tx, user, adj).await?;
        Some(adj)
    };
    sqlx::query("UPDATE inventory_counts SET status='POSTED', adjustment_id=$2, posted_by=$3, posted_at=now(), updated_at=now() WHERE id=$1")
        .bind(count_id).bind(adjustment_id).bind(user.id).execute(&mut *tx).await?;
    audit::log(&mut tx, Some(user.id), "POST", "inventory_count", Some(count_id.to_string()), json!({"count_no": no, "adjustment_id": adjustment_id})).await?;
    tx.commit().await?;
    Ok(adjustment_id)
}

pub async fn count_cancel(pool: &PgPool, user: &CurrentUser, id: Uuid) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    let st = docs::lock_status(&mut tx, "inventory_counts", id).await?;
    if st != "IN_PROGRESS" {
        return Err(AppError::Conflict(format!("The count is {st}")));
    }
    sqlx::query("UPDATE inventory_counts SET status='CANCELLED', updated_at=now() WHERE id=$1").bind(id).execute(&mut *tx).await?;
    audit::log(&mut tx, Some(user.id), "CANCEL", "inventory_count", Some(id.to_string()), json!({})).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn count_get(pool: &PgPool, id: Uuid) -> AppResult<Value> {
    let header = common::one_json(pool,
        "SELECT c.*, w.code AS warehouse_code, w.name AS warehouse_name, l.code AS location_code, a.adjustment_no
         FROM inventory_counts c JOIN warehouses w ON w.id = c.warehouse_id LEFT JOIN warehouse_locations l ON l.id = c.location_id
         LEFT JOIN stock_adjustments a ON a.id = c.adjustment_id WHERE c.id = $1", id)
        .await?.ok_or_else(|| AppError::NotFound("Inventory count".into()))?;
    let items = common::list_json(pool,
        "SELECT i.*, p.sku, p.name AS product_name, p.uom, l.code AS location_code, lt.lot_number, lt.expiry_date,
                i.counted_quantity - i.system_quantity AS variance,
                (i.counted_quantity - i.system_quantity) * COALESCE(lt.unit_cost, i.unit_cost, p.cost_price) AS variance_value
         FROM inventory_count_items i JOIN products p ON p.id = i.product_id JOIN warehouse_locations l ON l.id = i.location_id
         LEFT JOIN inventory_lots lt ON lt.id = i.lot_id WHERE i.inventory_count_id = $1 ORDER BY l.code, p.sku, lt.lot_number", id).await?;
    Ok(json!({"header": header, "items": items}))
}

pub async fn count_list(pool: &PgPool, p: &ListParams) -> AppResult<Page> {
    let p2 = p.clone();
    paged(pool,
        "c.id, c.count_no, c.count_date, c.status, c.notes, w.code AS warehouse_code, l.code AS location_code, a.adjustment_no,
         (SELECT count(*) FROM inventory_count_items i WHERE i.inventory_count_id = c.id) AS line_count,
         (SELECT count(*) FROM inventory_count_items i WHERE i.inventory_count_id = c.id AND i.counted_quantity IS NOT NULL) AS counted_count",
        |q| {
            q.push("FROM inventory_counts c JOIN warehouses w ON w.id = c.warehouse_id LEFT JOIN warehouse_locations l ON l.id = c.location_id
                    LEFT JOIN stock_adjustments a ON a.id = c.adjustment_id WHERE true");
            if let Some(s) = &p2.status { q.push(" AND c.status = ").push_bind(s.clone()); }
            if let Some(w) = p2.warehouse_id { q.push(" AND c.warehouse_id = ").push_bind(w); }
        },
        &p.order_by(&[("count_no", "c.count_no"), ("count_date", "c.count_date"), ("status", "c.status")], "c.count_date DESC, c.count_no DESC"),
        p).await
}
