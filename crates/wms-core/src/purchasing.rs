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
use crate::receipts::{self, ReceiptInput, ReceiptLine};
use crate::seq;

#[derive(Deserialize)]
pub struct PoLine {
    pub product_id: Uuid,
    pub quantity: Decimal,
    #[serde(default)]
    pub unit_price: Decimal,
    pub notes: Option<String>,
}

#[derive(Deserialize)]
pub struct PoInput {
    pub id: Option<Uuid>,
    pub supplier_id: Uuid,
    pub warehouse_id: Uuid,
    pub order_date: NaiveDate,
    pub expected_date: Option<NaiveDate>,
    pub notes: Option<String>,
    pub items: Vec<PoLine>,
}

pub async fn save(pool: &PgPool, user: &CurrentUser, input: PoInput) -> AppResult<Uuid> {
    docs::non_empty(&input.items)?;
    if input.expected_date.is_some_and(|d| d < input.order_date) {
        return Err(validation("Expected delivery date cannot be before the order date"));
    }
    let mut tx = pool.begin().await?;
    let sup_status: Option<String> = sqlx::query_scalar("SELECT status FROM suppliers WHERE id = $1")
        .bind(input.supplier_id).fetch_optional(&mut *tx).await?;
    match sup_status.as_deref() {
        Some("ACTIVE") => {}
        Some(_) => return Err(validation("The supplier is inactive")),
        None => return Err(AppError::NotFound("Supplier".into())),
    }
    docs::ensure_active_warehouse(&mut tx, input.warehouse_id).await?;
    let mut total = Decimal::ZERO;
    for (i, l) in input.items.iter().enumerate() {
        let (sku, _, _) = docs::ensure_active_product(&mut tx, l.product_id).await?;
        if l.quantity <= Decimal::ZERO || l.unit_price < Decimal::ZERO {
            return Err(validation(format!("Line {} ({sku}): quantity must be > 0 and price >= 0", i + 1)));
        }
        total += l.quantity * l.unit_price;
    }
    let id = match input.id {
        Some(id) => {
            let status = docs::lock_status(&mut tx, "purchase_orders", id).await?;
            if !["DRAFT", "PENDING"].contains(&status.as_str()) {
                return Err(AppError::Conflict(format!("A {status} purchase order cannot be edited")));
            }
            sqlx::query("UPDATE purchase_orders SET supplier_id=$2, warehouse_id=$3, order_date=$4, expected_date=$5, notes=$6, total_amount=$7, updated_at=now() WHERE id=$1")
                .bind(id).bind(input.supplier_id).bind(input.warehouse_id).bind(input.order_date).bind(input.expected_date).bind(opt(&input.notes)).bind(total)
                .execute(&mut *tx).await?;
            sqlx::query("DELETE FROM purchase_order_items WHERE purchase_order_id = $1").bind(id).execute(&mut *tx).await?;
            id
        }
        None => {
            let no = seq::next_no(&mut tx, "PO", input.order_date).await?;
            sqlx::query_scalar(
                "INSERT INTO purchase_orders (po_no, supplier_id, warehouse_id, order_date, expected_date, notes, total_amount, created_by)
                 VALUES ($1,$2,$3,$4,$5,$6,$7,$8) RETURNING id")
                .bind(no).bind(input.supplier_id).bind(input.warehouse_id).bind(input.order_date).bind(input.expected_date)
                .bind(opt(&input.notes)).bind(total).bind(user.id).fetch_one(&mut *tx).await?
        }
    };
    for (i, l) in input.items.iter().enumerate() {
        sqlx::query("INSERT INTO purchase_order_items (purchase_order_id, line_no, product_id, quantity, unit_price, notes) VALUES ($1,$2,$3,$4,$5,$6)")
            .bind(id).bind(i as i32 + 1).bind(l.product_id).bind(l.quantity).bind(l.unit_price).bind(opt(&l.notes))
            .execute(&mut *tx).await?;
    }
    audit::log(&mut tx, Some(user.id), if input.id.is_some() { "UPDATE" } else { "CREATE" }, "purchase_order", Some(id.to_string()), json!({"total": total})).await?;
    tx.commit().await?;
    Ok(id)
}

/// Status transitions. Approval/cancel need `po.approve`; submit needs `po.manage` (checked by caller).
pub async fn set_status(pool: &PgPool, user: &CurrentUser, id: Uuid, action: &str) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    let status = docs::lock_status(&mut tx, "purchase_orders", id).await?;
    let new = match (action, status.as_str()) {
        ("submit", "DRAFT") => "PENDING",
        ("approve", "DRAFT" | "PENDING") => "APPROVED",
        ("cancel", "DRAFT" | "PENDING" | "APPROVED") => "CANCELLED",
        ("close", "PARTIALLY_RECEIVED") => "COMPLETED",
        ("reopen", "PENDING") => "DRAFT",
        _ => return Err(AppError::Conflict(format!("Cannot {action} a purchase order that is {status}"))),
    };
    if action == "cancel" {
        let has_drafts: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM goods_receipts WHERE purchase_order_id=$1 AND status='DRAFT')")
            .bind(id).fetch_one(&mut *tx).await?;
        if has_drafts {
            return Err(AppError::Conflict("Cancel or post the draft receipts of this order first".into()));
        }
    }
    sqlx::query("UPDATE purchase_orders SET status=$2, updated_at=now(),
                   approved_by = CASE WHEN $2='APPROVED' THEN $3 ELSE approved_by END,
                   approved_at = CASE WHEN $2='APPROVED' THEN now() ELSE approved_at END WHERE id=$1")
        .bind(id).bind(new).bind(user.id).execute(&mut *tx).await?;
    audit::log(&mut tx, Some(user.id), &action.to_uppercase(), "purchase_order", Some(id.to_string()), json!({"from": status, "to": new})).await?;
    tx.commit().await?;
    Ok(())
}

/// Recomputes APPROVED / PARTIALLY_RECEIVED / COMPLETED from received quantities. Caller holds the PO lock.
pub async fn refresh_status(conn: &mut PgConnection, id: Uuid) -> AppResult<()> {
    sqlx::query(
        "UPDATE purchase_orders po SET updated_at = now(), status = CASE
            WHEN NOT EXISTS (SELECT 1 FROM purchase_order_items i WHERE i.purchase_order_id = po.id AND i.received_quantity < i.quantity) THEN 'COMPLETED'
            WHEN EXISTS (SELECT 1 FROM purchase_order_items i WHERE i.purchase_order_id = po.id AND i.received_quantity > 0) THEN 'PARTIALLY_RECEIVED'
            ELSE status END
         WHERE id = $1 AND status IN ('APPROVED','PARTIALLY_RECEIVED')",
    )
    .bind(id)
    .execute(conn)
    .await?;
    Ok(())
}

/// Creates a draft goods receipt for everything still outstanding on the order.
pub async fn create_receipt(pool: &PgPool, user: &CurrentUser, id: Uuid, receipt_date: NaiveDate) -> AppResult<Uuid> {
    let mut tx = pool.begin().await?;
    let (supplier_id, warehouse_id, status, po_no): (Uuid, Uuid, String, String) =
        sqlx::query_as("SELECT supplier_id, warehouse_id, status, po_no FROM purchase_orders WHERE id = $1 FOR UPDATE")
            .bind(id).fetch_optional(&mut *tx).await?.ok_or_else(|| AppError::NotFound("Purchase order".into()))?;
    if !["APPROVED", "PARTIALLY_RECEIVED"].contains(&status.as_str()) {
        return Err(AppError::Conflict(format!("Purchase order is {status}; approve it before receiving")));
    }
    let lines: Vec<(Uuid, Uuid, Decimal, Decimal, Option<Uuid>)> = sqlx::query_as(
        "SELECT i.id, i.product_id, i.quantity - i.received_quantity
                  - COALESCE((SELECT sum(ri.quantity) FROM goods_receipt_items ri JOIN goods_receipts r ON r.id = ri.goods_receipt_id
                               WHERE ri.purchase_order_item_id = i.id AND r.status = 'DRAFT'),0),
                i.unit_price, p.default_location_id
         FROM purchase_order_items i JOIN products p ON p.id = i.product_id
         WHERE i.purchase_order_id = $1 ORDER BY i.line_no")
        .bind(id).fetch_all(&mut *tx).await?;
    let mut items = Vec::new();
    for (poi, product_id, outstanding, price, def_loc) in lines {
        if outstanding <= Decimal::ZERO {
            continue;
        }
        // use the product's default location only if it is in the receiving warehouse
        let loc_ok: bool = match def_loc {
            Some(l) => sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM warehouse_locations WHERE id=$1 AND warehouse_id=$2 AND status='ACTIVE')")
                .bind(l).bind(warehouse_id).fetch_one(&mut *tx).await?,
            None => false,
        };
        items.push(ReceiptLine {
            product_id,
            location_id: if loc_ok { def_loc } else { None },
            purchase_order_item_id: Some(poi),
            expected_quantity: Some(outstanding),
            quantity: outstanding,
            unit_cost: price,
            lot_number: None,
            expiry_date: None,
            notes: None,
        });
    }
    if items.is_empty() {
        return Err(AppError::Conflict("Nothing left to receive on this order (check existing draft receipts)".into()));
    }
    let rid = receipts::save_tx(&mut tx, user, ReceiptInput {
        id: None, request_id: None, receipt_date, supplier_id: Some(supplier_id), warehouse_id,
        purchase_order_id: Some(id), notes: Some(format!("From purchase order {po_no}")), items,
    }).await?;
    tx.commit().await?;
    Ok(rid)
}

pub async fn get(pool: &PgPool, id: Uuid) -> AppResult<Value> {
    let header = common::one_json(pool,
        "SELECT po.*, s.code AS supplier_code, s.name AS supplier_name, s.address AS supplier_address, s.phone AS supplier_phone,
                w.code AS warehouse_code, w.name AS warehouse_name, cu.full_name AS created_by_name, au.full_name AS approved_by_name
         FROM purchase_orders po JOIN suppliers s ON s.id = po.supplier_id JOIN warehouses w ON w.id = po.warehouse_id
         LEFT JOIN users cu ON cu.id = po.created_by LEFT JOIN users au ON au.id = po.approved_by WHERE po.id = $1", id)
        .await?.ok_or_else(|| AppError::NotFound("Purchase order".into()))?;
    let items = common::list_json(pool,
        "SELECT i.*, p.sku, p.name AS product_name, p.uom, i.quantity * i.unit_price AS line_total,
                GREATEST(i.quantity - i.received_quantity, 0) AS outstanding_quantity
         FROM purchase_order_items i JOIN products p ON p.id = i.product_id WHERE i.purchase_order_id = $1 ORDER BY i.line_no", id).await?;
    let receipts = common::list_json(pool,
        "SELECT id, receipt_no, receipt_date, status FROM goods_receipts WHERE purchase_order_id = $1 ORDER BY receipt_date, receipt_no", id).await?;
    Ok(json!({"header": header, "items": items, "receipts": receipts}))
}

pub async fn list(pool: &PgPool, p: &ListParams) -> AppResult<Page> {
    let p2 = p.clone();
    let pattern = p.search_pattern();
    paged(pool,
        "po.id, po.po_no, po.order_date, po.expected_date, po.status, po.total_amount, s.name AS supplier_name, w.code AS warehouse_code,
         (SELECT COALESCE(sum(GREATEST(i.quantity - i.received_quantity,0)),0) FROM purchase_order_items i WHERE i.purchase_order_id = po.id) AS outstanding_quantity",
        |q| {
            q.push("FROM purchase_orders po JOIN suppliers s ON s.id = po.supplier_id JOIN warehouses w ON w.id = po.warehouse_id WHERE true");
            if let Some(pat) = &pattern {
                q.push(" AND (po.po_no ILIKE ").push_bind(pat.clone()).push(" OR s.name ILIKE ").push_bind(pat.clone()).push(")");
            }
            if let Some(s) = &p2.status { q.push(" AND po.status = ").push_bind(s.clone()); }
            if let Some(s) = p2.supplier_id { q.push(" AND po.supplier_id = ").push_bind(s); }
            if let Some(w) = p2.warehouse_id { q.push(" AND po.warehouse_id = ").push_bind(w); }
            if let Some(d) = p2.date_from { q.push(" AND po.order_date >= ").push_bind(d); }
            if let Some(d) = p2.date_to { q.push(" AND po.order_date <= ").push_bind(d); }
        },
        &p.order_by(&[("po_no", "po.po_no"), ("order_date", "po.order_date"), ("expected_date", "po.expected_date"),
                      ("status", "po.status"), ("total_amount", "po.total_amount"), ("supplier_name", "s.name")], "po.order_date DESC, po.po_no DESC"),
        p).await
}
