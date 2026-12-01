use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::audit;
use crate::auth::CurrentUser;
use crate::common::{self, opt, paged, ListParams, Page};
use crate::docs;
use crate::error::{validation, AppError, AppResult};
use crate::inventory::{self, OutRequest, Posting};
use crate::seq;

#[derive(Deserialize)]
pub struct TransferLine {
    pub product_id: Uuid,
    pub source_location_id: Option<Uuid>,
    pub destination_location_id: Option<Uuid>,
    pub lot_id: Option<Uuid>,
    pub quantity: Decimal,
    pub notes: Option<String>,
}

#[derive(Deserialize)]
pub struct TransferInput {
    pub id: Option<Uuid>,
    pub request_id: Option<Uuid>,
    pub transfer_date: NaiveDate,
    pub source_warehouse_id: Uuid,
    pub destination_warehouse_id: Uuid,
    pub notes: Option<String>,
    pub items: Vec<TransferLine>,
}

pub async fn save(pool: &PgPool, user: &CurrentUser, input: TransferInput) -> AppResult<Uuid> {
    let mut tx = pool.begin().await?;
    if input.id.is_none() {
        if let Some(id) = docs::existing_by_request(&mut tx, "stock_transfers", input.request_id).await? {
            return Ok(id);
        }
    }
    docs::non_empty(&input.items)?;
    docs::ensure_active_warehouse(&mut tx, input.source_warehouse_id).await?;
    docs::ensure_active_warehouse(&mut tx, input.destination_warehouse_id).await?;
    let dest_default = inventory::default_location(&mut tx, input.destination_warehouse_id).await?;
    for (i, l) in input.items.iter().enumerate() {
        let (sku, _, _) = docs::ensure_active_product(&mut tx, l.product_id).await?;
        if l.quantity <= Decimal::ZERO {
            return Err(validation(format!("Line {} ({sku}): quantity must be greater than zero", i + 1)));
        }
        if let Some(src) = l.source_location_id {
            inventory::ensure_location(&mut tx, input.source_warehouse_id, src).await?;
        }
        let dest = l.destination_location_id.unwrap_or(dest_default);
        inventory::ensure_location(&mut tx, input.destination_warehouse_id, dest).await?;
        if input.source_warehouse_id == input.destination_warehouse_id && l.source_location_id.is_none() {
            return Err(validation(format!("Line {} ({sku}): choose a source location for a transfer inside one warehouse", i + 1)));
        }
        if input.source_warehouse_id == input.destination_warehouse_id && l.source_location_id == Some(dest) {
            return Err(validation(format!("Line {} ({sku}): source and destination location are the same", i + 1)));
        }
    }
    let id = match input.id {
        Some(id) => {
            docs::require_draft(&mut tx, "stock_transfers", id).await?;
            sqlx::query("UPDATE stock_transfers SET transfer_date=$2, source_warehouse_id=$3, destination_warehouse_id=$4, notes=$5, updated_at=now() WHERE id=$1")
                .bind(id).bind(input.transfer_date).bind(input.source_warehouse_id).bind(input.destination_warehouse_id).bind(opt(&input.notes))
                .execute(&mut *tx).await?;
            sqlx::query("DELETE FROM stock_transfer_items WHERE stock_transfer_id = $1").bind(id).execute(&mut *tx).await?;
            id
        }
        None => {
            let no = seq::next_no(&mut tx, "TR", input.transfer_date).await?;
            sqlx::query_scalar(
                "INSERT INTO stock_transfers (transfer_no, transfer_date, source_warehouse_id, destination_warehouse_id, notes, request_id, created_by)
                 VALUES ($1,$2,$3,$4,$5,$6,$7) RETURNING id")
                .bind(no).bind(input.transfer_date).bind(input.source_warehouse_id).bind(input.destination_warehouse_id)
                .bind(opt(&input.notes)).bind(input.request_id).bind(user.id).fetch_one(&mut *tx).await?
        }
    };
    for (i, l) in input.items.iter().enumerate() {
        sqlx::query("INSERT INTO stock_transfer_items (stock_transfer_id, line_no, product_id, source_location_id, destination_location_id, lot_id, quantity, notes)
                     VALUES ($1,$2,$3,$4,$5,$6,$7,$8)")
            .bind(id).bind(i as i32 + 1).bind(l.product_id).bind(l.source_location_id).bind(l.destination_location_id.unwrap_or(dest_default))
            .bind(l.lot_id).bind(l.quantity).bind(opt(&l.notes)).execute(&mut *tx).await?;
    }
    audit::log(&mut tx, Some(user.id), if input.id.is_some() { "UPDATE" } else { "CREATE" }, "stock_transfer", Some(id.to_string()), json!({"lines": input.items.len()})).await?;
    tx.commit().await?;
    Ok(id)
}

/// Moves stock: each allocation leaves the source and arrives at the destination with the
/// same lot (keeping cost and expiry) in one transaction. Transfers never go negative. Idempotent.
pub async fn post(pool: &PgPool, user: &CurrentUser, id: Uuid) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    match docs::lock_status(&mut tx, "stock_transfers", id).await?.as_str() {
        "POSTED" => return Ok(()),
        "CANCELLED" => return Err(AppError::Conflict("The transfer is cancelled".into())),
        _ => {}
    }
    let (no, date, src_wh, dst_wh): (String, NaiveDate, Uuid, Uuid) = sqlx::query_as(
        "SELECT transfer_no, transfer_date, source_warehouse_id, destination_warehouse_id FROM stock_transfers WHERE id = $1")
        .bind(id).fetch_one(&mut *tx).await?;
    docs::ensure_active_warehouse(&mut tx, src_wh).await?;
    docs::ensure_active_warehouse(&mut tx, dst_wh).await?;
    let lines: Vec<(Uuid, Option<Uuid>, Uuid, Option<Uuid>, Decimal)> = sqlx::query_as(
        "SELECT product_id, source_location_id, destination_location_id, lot_id, quantity FROM stock_transfer_items WHERE stock_transfer_id = $1 ORDER BY line_no")
        .bind(id).fetch_all(&mut *tx).await?;
    docs::non_empty(&lines)?;
    inventory::lock_products(&mut tx, &lines.iter().map(|l| l.0).collect::<Vec<_>>()).await?;
    let posting = Posting { txn_date: date, reference_type: "STOCK_TRANSFER", reference_id: id, reference_no: &no, user_id: Some(user.id) };
    for (product_id, src_loc, dst_loc, lot_id, qty) in &lines {
        inventory::ensure_location(&mut tx, dst_wh, *dst_loc).await?;
        let req = OutRequest { product_id: *product_id, warehouse_id: src_wh, location_id: *src_loc, lot_id: *lot_id, quantity: *qty, allow_negative: false };
        let allocs = inventory::allocate_out(&mut tx, &req).await?;
        for a in allocs {
            if src_wh == dst_wh && a.location_id == *dst_loc {
                return Err(validation("Stock is already in the destination location"));
            }
            inventory::apply(&mut tx, &posting, "TRANSFER_OUT", *product_id, src_wh, a.location_id, a.lot_id, -a.quantity, a.unit_cost, None).await?;
            inventory::apply(&mut tx, &posting, "TRANSFER_IN", *product_id, dst_wh, *dst_loc, a.lot_id, a.quantity, a.unit_cost, None).await?;
        }
    }
    sqlx::query("UPDATE stock_transfers SET status='POSTED', posted_by=$2, posted_at=now(), updated_at=now() WHERE id=$1")
        .bind(id).bind(user.id).execute(&mut *tx).await?;
    audit::log(&mut tx, Some(user.id), "POST", "stock_transfer", Some(id.to_string()), json!({"transfer_no": no})).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn cancel(pool: &PgPool, user: &CurrentUser, id: Uuid) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    docs::require_draft(&mut tx, "stock_transfers", id).await?;
    sqlx::query("UPDATE stock_transfers SET status='CANCELLED', updated_at=now() WHERE id=$1").bind(id).execute(&mut *tx).await?;
    audit::log(&mut tx, Some(user.id), "CANCEL", "stock_transfer", Some(id.to_string()), json!({})).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn get(pool: &PgPool, id: Uuid) -> AppResult<Value> {
    let header = common::one_json(pool,
        "SELECT t.*, sw.code AS source_warehouse_code, sw.name AS source_warehouse_name, dw.code AS destination_warehouse_code,
                dw.name AS destination_warehouse_name, cu.full_name AS created_by_name, pu.full_name AS posted_by_name
         FROM stock_transfers t JOIN warehouses sw ON sw.id = t.source_warehouse_id JOIN warehouses dw ON dw.id = t.destination_warehouse_id
         LEFT JOIN users cu ON cu.id = t.created_by LEFT JOIN users pu ON pu.id = t.posted_by WHERE t.id = $1", id)
        .await?.ok_or_else(|| AppError::NotFound("Stock transfer".into()))?;
    let items = common::list_json(pool,
        "SELECT i.*, p.sku, p.name AS product_name, p.uom, sl.code AS source_location_code, dl.code AS destination_location_code, lt.lot_number
         FROM stock_transfer_items i JOIN products p ON p.id = i.product_id LEFT JOIN warehouse_locations sl ON sl.id = i.source_location_id
         JOIN warehouse_locations dl ON dl.id = i.destination_location_id LEFT JOIN inventory_lots lt ON lt.id = i.lot_id
         WHERE i.stock_transfer_id = $1 ORDER BY i.line_no", id).await?;
    Ok(json!({"header": header, "items": items}))
}

pub async fn list(pool: &PgPool, p: &ListParams) -> AppResult<Page> {
    let p2 = p.clone();
    let pattern = p.search_pattern();
    paged(pool,
        "t.id, t.transfer_no, t.transfer_date, t.status, t.notes, sw.code AS source_warehouse_code, dw.code AS destination_warehouse_code, t.posted_at,
         (SELECT count(*) FROM stock_transfer_items i WHERE i.stock_transfer_id = t.id) AS line_count,
         (SELECT COALESCE(sum(i.quantity),0) FROM stock_transfer_items i WHERE i.stock_transfer_id = t.id) AS total_quantity",
        |q| {
            q.push("FROM stock_transfers t JOIN warehouses sw ON sw.id = t.source_warehouse_id JOIN warehouses dw ON dw.id = t.destination_warehouse_id WHERE true");
            if let Some(pat) = &pattern { q.push(" AND (t.transfer_no ILIKE ").push_bind(pat.clone()).push(" OR t.notes ILIKE ").push_bind(pat.clone()).push(")"); }
            if let Some(s) = &p2.status { q.push(" AND t.status = ").push_bind(s.clone()); }
            if let Some(w) = p2.warehouse_id { q.push(" AND (t.source_warehouse_id = ").push_bind(w).push(" OR t.destination_warehouse_id = ").push_bind(w).push(")"); }
            if let Some(d) = p2.date_from { q.push(" AND t.transfer_date >= ").push_bind(d); }
            if let Some(d) = p2.date_to { q.push(" AND t.transfer_date <= ").push_bind(d); }
            if let Some(pid) = p2.product_id {
                q.push(" AND EXISTS (SELECT 1 FROM stock_transfer_items i WHERE i.stock_transfer_id = t.id AND i.product_id = ").push_bind(pid).push(")");
            }
        },
        &p.order_by(&[("transfer_no", "t.transfer_no"), ("transfer_date", "t.transfer_date"), ("status", "t.status")], "t.transfer_date DESC, t.transfer_no DESC"),
        p).await
}
