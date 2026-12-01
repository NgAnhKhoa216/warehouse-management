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
use crate::inventory::{self, Posting};
use crate::purchasing;
use crate::seq;

#[derive(Deserialize, Clone)]
pub struct ReceiptLine {
    pub product_id: Uuid,
    pub location_id: Option<Uuid>,
    pub purchase_order_item_id: Option<Uuid>,
    pub expected_quantity: Option<Decimal>,
    pub quantity: Decimal,
    #[serde(default)]
    pub unit_cost: Decimal,
    pub lot_number: Option<String>,
    pub expiry_date: Option<NaiveDate>,
    pub notes: Option<String>,
}

#[derive(Deserialize, Clone)]
pub struct ReceiptInput {
    pub id: Option<Uuid>,
    pub request_id: Option<Uuid>,
    pub receipt_date: NaiveDate,
    pub supplier_id: Option<Uuid>,
    pub warehouse_id: Uuid,
    pub purchase_order_id: Option<Uuid>,
    pub notes: Option<String>,
    pub items: Vec<ReceiptLine>,
}

pub async fn save(pool: &PgPool, user: &CurrentUser, input: ReceiptInput) -> AppResult<Uuid> {
    let mut tx = pool.begin().await?;
    let id = save_tx(&mut tx, user, input).await?;
    tx.commit().await?;
    Ok(id)
}

pub async fn save_tx(tx: &mut PgConnection, user: &CurrentUser, input: ReceiptInput) -> AppResult<Uuid> {
    if input.id.is_none() {
        if let Some(id) = docs::existing_by_request(tx, "goods_receipts", input.request_id).await? {
            return Ok(id);
        }
    }
    docs::non_empty(&input.items)?;
    docs::ensure_active_warehouse(tx, input.warehouse_id).await?;
    if let Some(po_id) = input.purchase_order_id {
        let (supplier_id, wh, status): (Uuid, Uuid, String) =
            sqlx::query_as("SELECT supplier_id, warehouse_id, status FROM purchase_orders WHERE id = $1")
                .bind(po_id).fetch_optional(&mut *tx).await?.ok_or_else(|| AppError::NotFound("Purchase order".into()))?;
        if !["APPROVED", "PARTIALLY_RECEIVED"].contains(&status.as_str()) {
            return Err(validation(format!("Purchase order is {status}; only approved orders can be received")));
        }
        if input.supplier_id.is_some_and(|s| s != supplier_id) {
            return Err(validation("Supplier does not match the purchase order"));
        }
        if wh != input.warehouse_id {
            // allowed, but stated explicitly so it is a conscious choice
            tracing::info!("receipt for PO {po_id} goes to a different warehouse than ordered");
        }
    }
    let default_loc = inventory::default_location(tx, input.warehouse_id).await?;
    for (i, l) in input.items.iter().enumerate() {
        let (sku, _, _) = docs::ensure_active_product(tx, l.product_id).await?;
        if l.quantity <= Decimal::ZERO {
            return Err(validation(format!("Line {} ({sku}): quantity must be greater than zero", i + 1)));
        }
        if l.unit_cost < Decimal::ZERO {
            return Err(validation(format!("Line {} ({sku}): unit cost cannot be negative", i + 1)));
        }
        inventory::ensure_location(tx, input.warehouse_id, l.location_id.unwrap_or(default_loc)).await?;
        if let Some(poi) = l.purchase_order_item_id {
            let ok: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM purchase_order_items WHERE id=$1 AND purchase_order_id IS NOT DISTINCT FROM $2 AND product_id=$3)")
                .bind(poi).bind(input.purchase_order_id).bind(l.product_id).fetch_one(&mut *tx).await?;
            if !ok {
                return Err(validation(format!("Line {} ({sku}) does not match the purchase order", i + 1)));
            }
        }
    }

    let id = match input.id {
        Some(id) => {
            docs::require_draft(tx, "goods_receipts", id).await?;
            sqlx::query("UPDATE goods_receipts SET receipt_date=$2, supplier_id=$3, warehouse_id=$4, purchase_order_id=$5, notes=$6, updated_at=now() WHERE id=$1")
                .bind(id).bind(input.receipt_date).bind(input.supplier_id).bind(input.warehouse_id).bind(input.purchase_order_id).bind(opt(&input.notes))
                .execute(&mut *tx).await?;
            sqlx::query("DELETE FROM goods_receipt_items WHERE goods_receipt_id = $1").bind(id).execute(&mut *tx).await?;
            id
        }
        None => {
            let no = seq::next_no(tx, "GR", input.receipt_date).await?;
            sqlx::query_scalar(
                "INSERT INTO goods_receipts (receipt_no, receipt_date, supplier_id, warehouse_id, purchase_order_id, notes, request_id, created_by)
                 VALUES ($1,$2,$3,$4,$5,$6,$7,$8) RETURNING id")
                .bind(no).bind(input.receipt_date).bind(input.supplier_id).bind(input.warehouse_id).bind(input.purchase_order_id)
                .bind(opt(&input.notes)).bind(input.request_id).bind(user.id)
                .fetch_one(&mut *tx).await?
        }
    };
    for (i, l) in input.items.iter().enumerate() {
        sqlx::query(
            "INSERT INTO goods_receipt_items (goods_receipt_id, line_no, product_id, location_id, purchase_order_item_id, expected_quantity,
               quantity, unit_cost, lot_number, expiry_date, notes) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)")
            .bind(id).bind(i as i32 + 1).bind(l.product_id).bind(l.location_id.unwrap_or(default_loc)).bind(l.purchase_order_item_id)
            .bind(l.expected_quantity).bind(l.quantity).bind(l.unit_cost).bind(opt(&l.lot_number)).bind(l.expiry_date).bind(opt(&l.notes))
            .execute(&mut *tx).await?;
    }
    audit::log(tx, Some(user.id), if input.id.is_some() { "UPDATE" } else { "CREATE" }, "goods_receipt", Some(id.to_string()),
        json!({"lines": input.items.len()})).await?;
    Ok(id)
}

/// Confirms a receipt: creates/updates lots, increases balances, writes the ledger and
/// updates purchase-order received quantities — all in one transaction. Idempotent.
pub async fn post(pool: &PgPool, user: &CurrentUser, id: Uuid) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    match docs::lock_status(&mut tx, "goods_receipts", id).await?.as_str() {
        "POSTED" => return Ok(()),
        "CANCELLED" => return Err(AppError::Conflict("The receipt is cancelled".into())),
        _ => {}
    }
    let (no, date, warehouse_id, po_id): (String, NaiveDate, Uuid, Option<Uuid>) =
        sqlx::query_as("SELECT receipt_no, receipt_date, warehouse_id, purchase_order_id FROM goods_receipts WHERE id = $1")
            .bind(id).fetch_one(&mut *tx).await?;
    docs::ensure_active_warehouse(&mut tx, warehouse_id).await?;
    #[allow(clippy::type_complexity)]
    let lines: Vec<(Uuid, i32, Uuid, Uuid, Option<Uuid>, Decimal, Decimal, Option<String>, Option<NaiveDate>)> = sqlx::query_as(
        "SELECT id, line_no, product_id, location_id, purchase_order_item_id, quantity, unit_cost, lot_number, expiry_date
         FROM goods_receipt_items WHERE goods_receipt_id = $1 ORDER BY line_no")
        .bind(id).fetch_all(&mut *tx).await?;
    docs::non_empty(&lines)?;
    if let Some(po) = po_id {
        let st: String = sqlx::query_scalar("SELECT status FROM purchase_orders WHERE id = $1 FOR UPDATE").bind(po).fetch_one(&mut *tx).await?;
        if !["APPROVED", "PARTIALLY_RECEIVED"].contains(&st.as_str()) {
            return Err(AppError::Conflict(format!("The purchase order is {st}; this receipt can no longer be posted against it")));
        }
    }
    inventory::lock_products(&mut tx, &lines.iter().map(|l| l.2).collect::<Vec<_>>()).await?;
    let posting = Posting { txn_date: date, reference_type: "GOODS_RECEIPT", reference_id: id, reference_no: &no, user_id: Some(user.id) };

    for (line_id, line_no, product_id, location_id, poi, qty, cost, lot_number, expiry) in &lines {
        let (sku, track_lots, track_expiry) = docs::ensure_active_product(&mut tx, *product_id).await?;
        if track_lots && lot_number.is_none() {
            return Err(validation(format!("Line {line_no} ({sku}): lot number is required")));
        }
        if track_expiry && expiry.is_none() {
            return Err(validation(format!("Line {line_no} ({sku}): expiry date is required")));
        }
        inventory::ensure_location(&mut tx, warehouse_id, *location_id).await?;
        let lot_no = lot_number.clone().unwrap_or_else(|| format!("{no}-{line_no}"));
        let lot_id = inventory::upsert_lot(&mut tx, *product_id, &lot_no, *expiry, *cost, *qty, "GOODS_RECEIPT", id).await?;
        inventory::apply(&mut tx, &posting, "RECEIPT", *product_id, warehouse_id, *location_id, lot_id, *qty, *cost, None).await?;
        sqlx::query("UPDATE goods_receipt_items SET lot_id = $2 WHERE id = $1").bind(line_id).bind(lot_id).execute(&mut *tx).await?;
        if let Some(poi) = poi {
            let over: Option<bool> = sqlx::query_scalar(
                "UPDATE purchase_order_items SET received_quantity = received_quantity + $2 WHERE id = $1
                 RETURNING received_quantity > quantity")
                .bind(poi).bind(qty).fetch_optional(&mut *tx).await?;
            if over == Some(true) {
                return Err(validation(format!("Line {line_no} ({sku}): received quantity exceeds the outstanding purchase order quantity")));
            }
        }
    }
    if let Some(po) = po_id {
        purchasing::refresh_status(&mut tx, po).await?;
    }
    sqlx::query("UPDATE goods_receipts SET status='POSTED', posted_by=$2, posted_at=now(), updated_at=now() WHERE id=$1")
        .bind(id).bind(user.id).execute(&mut *tx).await?;
    audit::log(&mut tx, Some(user.id), "POST", "goods_receipt", Some(id.to_string()), json!({"receipt_no": no})).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn cancel(pool: &PgPool, user: &CurrentUser, id: Uuid) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    docs::require_draft(&mut tx, "goods_receipts", id).await?;
    sqlx::query("UPDATE goods_receipts SET status='CANCELLED', updated_at=now() WHERE id=$1").bind(id).execute(&mut *tx).await?;
    audit::log(&mut tx, Some(user.id), "CANCEL", "goods_receipt", Some(id.to_string()), json!({})).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn get(pool: &PgPool, id: Uuid) -> AppResult<Value> {
    let header = common::one_json(pool,
        "SELECT r.*, s.name AS supplier_name, s.code AS supplier_code, w.code AS warehouse_code, w.name AS warehouse_name,
                po.po_no, cu.full_name AS created_by_name, pu.full_name AS posted_by_name
         FROM goods_receipts r LEFT JOIN suppliers s ON s.id = r.supplier_id JOIN warehouses w ON w.id = r.warehouse_id
         LEFT JOIN purchase_orders po ON po.id = r.purchase_order_id
         LEFT JOIN users cu ON cu.id = r.created_by LEFT JOIN users pu ON pu.id = r.posted_by WHERE r.id = $1", id)
        .await?.ok_or_else(|| AppError::NotFound("Goods receipt".into()))?;
    let items = common::list_json(pool,
        "SELECT i.*, p.sku, p.name AS product_name, p.uom, l.code AS location_code, i.quantity * i.unit_cost AS line_total
         FROM goods_receipt_items i JOIN products p ON p.id = i.product_id JOIN warehouse_locations l ON l.id = i.location_id
         WHERE i.goods_receipt_id = $1 ORDER BY i.line_no", id).await?;
    Ok(json!({"header": header, "items": items}))
}

pub async fn list(pool: &PgPool, p: &ListParams) -> AppResult<Page> {
    let p2 = p.clone();
    let pattern = p.search_pattern();
    paged(pool,
        "r.id, r.receipt_no, r.receipt_date, r.status, r.notes, s.name AS supplier_name, w.code AS warehouse_code, po.po_no, r.posted_at,
         (SELECT count(*) FROM goods_receipt_items i WHERE i.goods_receipt_id = r.id) AS line_count,
         (SELECT COALESCE(sum(i.quantity),0) FROM goods_receipt_items i WHERE i.goods_receipt_id = r.id) AS total_quantity,
         (SELECT COALESCE(sum(i.quantity*i.unit_cost),0) FROM goods_receipt_items i WHERE i.goods_receipt_id = r.id) AS total_amount",
        |q| {
            q.push("FROM goods_receipts r LEFT JOIN suppliers s ON s.id = r.supplier_id JOIN warehouses w ON w.id = r.warehouse_id
                    LEFT JOIN purchase_orders po ON po.id = r.purchase_order_id WHERE true");
            if let Some(pat) = &pattern {
                q.push(" AND (r.receipt_no ILIKE ").push_bind(pat.clone()).push(" OR s.name ILIKE ").push_bind(pat.clone())
                 .push(" OR po.po_no ILIKE ").push_bind(pat.clone()).push(")");
            }
            if let Some(s) = &p2.status { q.push(" AND r.status = ").push_bind(s.clone()); }
            if let Some(w) = p2.warehouse_id { q.push(" AND r.warehouse_id = ").push_bind(w); }
            if let Some(s) = p2.supplier_id { q.push(" AND r.supplier_id = ").push_bind(s); }
            if let Some(d) = p2.date_from { q.push(" AND r.receipt_date >= ").push_bind(d); }
            if let Some(d) = p2.date_to { q.push(" AND r.receipt_date <= ").push_bind(d); }
            if let Some(pid) = p2.product_id {
                q.push(" AND EXISTS (SELECT 1 FROM goods_receipt_items i WHERE i.goods_receipt_id = r.id AND i.product_id = ").push_bind(pid).push(")");
            }
        },
        &p.order_by(&[("receipt_no", "r.receipt_no"), ("receipt_date", "r.receipt_date"), ("status", "r.status"), ("supplier_name", "s.name")], "r.receipt_date DESC, r.receipt_no DESC"),
        p).await
}
