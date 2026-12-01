use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::audit;
use crate::auth::CurrentUser;
use crate::common::{self, opt, paged, required, ListParams, Page};
use crate::docs;
use crate::error::{validation, AppError, AppResult};
use crate::inventory::{self, OutRequest, Posting};
use crate::seq;

#[derive(Deserialize)]
pub struct IssueLine {
    pub product_id: Uuid,
    /// None = pick from any location in the warehouse (FEFO/FIFO)
    pub location_id: Option<Uuid>,
    /// None = FEFO/FIFO across lots
    pub lot_id: Option<Uuid>,
    pub quantity: Decimal,
    pub notes: Option<String>,
}

#[derive(Deserialize)]
pub struct IssueInput {
    pub id: Option<Uuid>,
    pub request_id: Option<Uuid>,
    pub issue_date: NaiveDate,
    pub warehouse_id: Uuid,
    pub recipient: Option<String>,
    pub department: Option<String>,
    pub customer: Option<String>,
    pub reference: Option<String>,
    pub reason: String,
    pub notes: Option<String>,
    pub items: Vec<IssueLine>,
}

pub async fn save(pool: &PgPool, user: &CurrentUser, input: IssueInput) -> AppResult<Uuid> {
    let mut tx = pool.begin().await?;
    if input.id.is_none() {
        if let Some(id) = docs::existing_by_request(&mut tx, "goods_issues", input.request_id).await? {
            return Ok(id);
        }
    }
    docs::non_empty(&input.items)?;
    let reason = required("Reason", &input.reason)?;
    docs::ensure_active_warehouse(&mut tx, input.warehouse_id).await?;
    for (i, l) in input.items.iter().enumerate() {
        let (sku, _, _) = docs::ensure_active_product(&mut tx, l.product_id).await?;
        if l.quantity <= Decimal::ZERO {
            return Err(validation(format!("Line {} ({sku}): quantity must be greater than zero", i + 1)));
        }
        if let Some(loc) = l.location_id {
            inventory::ensure_location(&mut tx, input.warehouse_id, loc).await?;
        }
        if let Some(lot) = l.lot_id {
            let ok: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM inventory_lots WHERE id=$1 AND product_id=$2)")
                .bind(lot).bind(l.product_id).fetch_one(&mut *tx).await?;
            if !ok {
                return Err(validation(format!("Line {} ({sku}): lot does not belong to the product", i + 1)));
            }
        }
    }
    let id = match input.id {
        Some(id) => {
            docs::require_draft(&mut tx, "goods_issues", id).await?;
            sqlx::query("UPDATE goods_issues SET issue_date=$2, warehouse_id=$3, recipient=$4, department=$5, customer=$6, reference=$7, reason=$8, notes=$9, updated_at=now() WHERE id=$1")
                .bind(id).bind(input.issue_date).bind(input.warehouse_id).bind(opt(&input.recipient)).bind(opt(&input.department))
                .bind(opt(&input.customer)).bind(opt(&input.reference)).bind(&reason).bind(opt(&input.notes))
                .execute(&mut *tx).await?;
            sqlx::query("DELETE FROM goods_issue_items WHERE goods_issue_id = $1").bind(id).execute(&mut *tx).await?;
            id
        }
        None => {
            let no = seq::next_no(&mut tx, "GI", input.issue_date).await?;
            sqlx::query_scalar(
                "INSERT INTO goods_issues (issue_no, issue_date, warehouse_id, recipient, department, customer, reference, reason, notes, request_id, created_by)
                 VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) RETURNING id")
                .bind(no).bind(input.issue_date).bind(input.warehouse_id).bind(opt(&input.recipient)).bind(opt(&input.department))
                .bind(opt(&input.customer)).bind(opt(&input.reference)).bind(&reason).bind(opt(&input.notes)).bind(input.request_id).bind(user.id)
                .fetch_one(&mut *tx).await?
        }
    };
    for (i, l) in input.items.iter().enumerate() {
        sqlx::query("INSERT INTO goods_issue_items (goods_issue_id, line_no, product_id, location_id, lot_id, quantity, notes) VALUES ($1,$2,$3,$4,$5,$6,$7)")
            .bind(id).bind(i as i32 + 1).bind(l.product_id).bind(l.location_id).bind(l.lot_id).bind(l.quantity).bind(opt(&l.notes))
            .execute(&mut *tx).await?;
    }
    audit::log(&mut tx, Some(user.id), if input.id.is_some() { "UPDATE" } else { "CREATE" }, "goods_issue", Some(id.to_string()), json!({"lines": input.items.len()})).await?;
    tx.commit().await?;
    Ok(id)
}

/// Validates availability and removes stock (FEFO/FIFO) atomically. Idempotent.
pub async fn post(pool: &PgPool, user: &CurrentUser, id: Uuid) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    match docs::lock_status(&mut tx, "goods_issues", id).await?.as_str() {
        "POSTED" => return Ok(()),
        "CANCELLED" => return Err(AppError::Conflict("The goods issue is cancelled".into())),
        _ => {}
    }
    let (no, date, warehouse_id, reason): (String, NaiveDate, Uuid, String) =
        sqlx::query_as("SELECT issue_no, issue_date, warehouse_id, reason FROM goods_issues WHERE id = $1").bind(id).fetch_one(&mut *tx).await?;
    docs::ensure_active_warehouse(&mut tx, warehouse_id).await?;
    let lines: Vec<(Uuid, Uuid, Option<Uuid>, Option<Uuid>, Decimal)> = sqlx::query_as(
        "SELECT id, product_id, location_id, lot_id, quantity FROM goods_issue_items WHERE goods_issue_id = $1 ORDER BY line_no")
        .bind(id).fetch_all(&mut *tx).await?;
    docs::non_empty(&lines)?;
    inventory::lock_products(&mut tx, &lines.iter().map(|l| l.1).collect::<Vec<_>>()).await?;
    let allow_negative = inventory::negative_allowed(&mut tx, user).await?;
    let posting = Posting { txn_date: date, reference_type: "GOODS_ISSUE", reference_id: id, reference_no: &no, user_id: Some(user.id) };
    for (line_id, product_id, location_id, lot_id, qty) in &lines {
        docs::ensure_active_product(&mut tx, *product_id).await?;
        let req = OutRequest { product_id: *product_id, warehouse_id, location_id: *location_id, lot_id: *lot_id, quantity: *qty, allow_negative };
        let allocs = inventory::remove(&mut tx, &posting, "ISSUE", &req, Some(&reason)).await?;
        let cost: Decimal = allocs.iter().map(|a| a.quantity * a.unit_cost).sum();
        sqlx::query("UPDATE goods_issue_items SET total_cost = $2 WHERE id = $1").bind(line_id).bind(cost.round_dp(4)).execute(&mut *tx).await?;
    }
    sqlx::query("UPDATE goods_issues SET status='POSTED', posted_by=$2, posted_at=now(), updated_at=now() WHERE id=$1")
        .bind(id).bind(user.id).execute(&mut *tx).await?;
    audit::log(&mut tx, Some(user.id), "POST", "goods_issue", Some(id.to_string()), json!({"issue_no": no, "negative_allowed": allow_negative})).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn cancel(pool: &PgPool, user: &CurrentUser, id: Uuid) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    docs::require_draft(&mut tx, "goods_issues", id).await?;
    sqlx::query("UPDATE goods_issues SET status='CANCELLED', updated_at=now() WHERE id=$1").bind(id).execute(&mut *tx).await?;
    audit::log(&mut tx, Some(user.id), "CANCEL", "goods_issue", Some(id.to_string()), json!({})).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn get(pool: &PgPool, id: Uuid) -> AppResult<Value> {
    let header = common::one_json(pool,
        "SELECT g.*, w.code AS warehouse_code, w.name AS warehouse_name, cu.full_name AS created_by_name, pu.full_name AS posted_by_name
         FROM goods_issues g JOIN warehouses w ON w.id = g.warehouse_id
         LEFT JOIN users cu ON cu.id = g.created_by LEFT JOIN users pu ON pu.id = g.posted_by WHERE g.id = $1", id)
        .await?.ok_or_else(|| AppError::NotFound("Goods issue".into()))?;
    let items = common::list_json(pool,
        "SELECT i.*, p.sku, p.name AS product_name, p.uom, l.code AS location_code, lt.lot_number
         FROM goods_issue_items i JOIN products p ON p.id = i.product_id LEFT JOIN warehouse_locations l ON l.id = i.location_id
         LEFT JOIN inventory_lots lt ON lt.id = i.lot_id WHERE i.goods_issue_id = $1 ORDER BY i.line_no", id).await?;
    // actual picks (location/lot) from the ledger once posted
    let picks = common::list_json(pool,
        "SELECT t.product_id, p.sku, l.code AS location_code, lt.lot_number, lt.expiry_date, -t.quantity AS quantity, t.unit_cost
         FROM inventory_transactions t JOIN products p ON p.id = t.product_id JOIN warehouse_locations l ON l.id = t.location_id
         JOIN inventory_lots lt ON lt.id = t.lot_id WHERE t.reference_id = $1 ORDER BY t.seq", id).await?;
    Ok(json!({"header": header, "items": items, "picks": picks}))
}

pub async fn list(pool: &PgPool, p: &ListParams) -> AppResult<Page> {
    let p2 = p.clone();
    let pattern = p.search_pattern();
    paged(pool,
        "g.id, g.issue_no, g.issue_date, g.status, g.recipient, g.department, g.customer, g.reference, g.reason, w.code AS warehouse_code, g.posted_at,
         (SELECT count(*) FROM goods_issue_items i WHERE i.goods_issue_id = g.id) AS line_count,
         (SELECT COALESCE(sum(i.quantity),0) FROM goods_issue_items i WHERE i.goods_issue_id = g.id) AS total_quantity,
         (SELECT COALESCE(sum(i.total_cost),0) FROM goods_issue_items i WHERE i.goods_issue_id = g.id) AS total_cost",
        |q| {
            q.push("FROM goods_issues g JOIN warehouses w ON w.id = g.warehouse_id WHERE true");
            if let Some(pat) = &pattern {
                q.push(" AND (g.issue_no ILIKE ").push_bind(pat.clone()).push(" OR g.recipient ILIKE ").push_bind(pat.clone())
                 .push(" OR g.customer ILIKE ").push_bind(pat.clone()).push(" OR g.reference ILIKE ").push_bind(pat.clone()).push(")");
            }
            if let Some(s) = &p2.status { q.push(" AND g.status = ").push_bind(s.clone()); }
            if let Some(w) = p2.warehouse_id { q.push(" AND g.warehouse_id = ").push_bind(w); }
            if let Some(d) = p2.date_from { q.push(" AND g.issue_date >= ").push_bind(d); }
            if let Some(d) = p2.date_to { q.push(" AND g.issue_date <= ").push_bind(d); }
            if let Some(pid) = p2.product_id {
                q.push(" AND EXISTS (SELECT 1 FROM goods_issue_items i WHERE i.goods_issue_id = g.id AND i.product_id = ").push_bind(pid).push(")");
            }
        },
        &p.order_by(&[("issue_no", "g.issue_no"), ("issue_date", "g.issue_date"), ("status", "g.status"), ("recipient", "g.recipient")], "g.issue_date DESC, g.issue_no DESC"),
        p).await
}
