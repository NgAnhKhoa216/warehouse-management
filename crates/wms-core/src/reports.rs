//! Dashboard, stock enquiries and reports. All figures come straight from PostgreSQL.

use chrono::{Duration, NaiveDate, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;

use sqlx::{Postgres, QueryBuilder};

use crate::common::{paged_inner, ListParams, Page};
use crate::error::{validation, AppResult};

pub async fn dashboard(pool: &PgPool, today: Option<NaiveDate>) -> AppResult<Value> {
    let today = today.unwrap_or_else(|| Utc::now().date_naive());
    let kpi: Value = sqlx::query_scalar(
        "SELECT row_to_json(k) FROM (SELECT
            (SELECT count(*) FROM products WHERE status = 'ACTIVE') AS total_products,
            (SELECT COALESCE(sum(on_hand),0) FROM product_stock_summary) AS total_quantity,
            (SELECT COALESCE(sum(stock_value),0) FROM product_stock_summary) AS total_value,
            (SELECT count(*) FROM products p JOIN product_stock_summary s ON s.product_id = p.id
               WHERE p.status = 'ACTIVE' AND s.on_hand > 0 AND s.on_hand <= p.min_stock) AS low_stock,
            (SELECT count(*) FROM products p JOIN product_stock_summary s ON s.product_id = p.id
               WHERE p.status = 'ACTIVE' AND s.on_hand <= 0) AS out_of_stock,
            (SELECT COALESCE(sum(quantity),0) FROM inventory_transactions WHERE txn_date = $1 AND txn_type = 'RECEIPT') AS stock_in_today,
            (SELECT COALESCE(-sum(quantity),0) FROM inventory_transactions WHERE txn_date = $1 AND txn_type = 'ISSUE') AS stock_out_today,
            (SELECT count(*) FROM goods_receipts WHERE status = 'DRAFT') + (SELECT count(*) FROM goods_issues WHERE status = 'DRAFT')
              + (SELECT count(*) FROM stock_transfers WHERE status = 'DRAFT') AS draft_documents,
            (SELECT count(*) FROM purchase_orders WHERE status IN ('APPROVED','PARTIALLY_RECEIVED')) AS open_purchase_orders
         ) k",
    )
    .bind(today)
    .fetch_one(pool)
    .await?;

    let movement: Value = sqlx::query_scalar(
        "SELECT COALESCE(json_agg(t ORDER BY t.day), '[]'::json) FROM (
           SELECT d::date AS day,
             COALESCE((SELECT sum(quantity) FROM inventory_transactions WHERE txn_date = d::date AND txn_type IN ('RECEIPT')),0) AS stock_in,
             COALESCE((SELECT -sum(quantity) FROM inventory_transactions WHERE txn_date = d::date AND txn_type IN ('ISSUE')),0) AS stock_out,
             COALESCE((SELECT sum(quantity) FROM inventory_transactions WHERE txn_date = d::date AND txn_type IN ('ADJUSTMENT','COUNT')),0) AS adjustments
           FROM generate_series($1::date - 29, $1::date, interval '1 day') d) t",
    )
    .bind(today)
    .fetch_one(pool)
    .await?;

    let by_category: Value = sqlx::query_scalar(
        "SELECT COALESCE(json_agg(t ORDER BY t.value DESC), '[]'::json) FROM (
           SELECT COALESCE(c.name, 'Uncategorised') AS category, sum(s.on_hand) AS quantity, sum(s.stock_value) AS value
           FROM products p JOIN product_stock_summary s ON s.product_id = p.id LEFT JOIN product_categories c ON c.id = p.category_id
           GROUP BY c.name HAVING sum(s.on_hand) <> 0) t",
    )
    .fetch_one(pool)
    .await?;

    let top_moving: Value = sqlx::query_scalar(
        "SELECT COALESCE(json_agg(t), '[]'::json) FROM (
           SELECT p.id, p.sku, p.name, -sum(t.quantity) AS issued_quantity, count(DISTINCT t.reference_id) AS documents
           FROM inventory_transactions t JOIN products p ON p.id = t.product_id
           WHERE t.txn_type = 'ISSUE' AND t.txn_date > $1::date - 30
           GROUP BY p.id ORDER BY issued_quantity DESC LIMIT 10) t",
    )
    .bind(today)
    .fetch_one(pool)
    .await?;

    let recent: Value = sqlx::query_scalar(
        "SELECT COALESCE(json_agg(t), '[]'::json) FROM (
           SELECT t.seq, t.occurred_at, t.txn_type, t.quantity, t.reference_no, t.reference_type, t.reference_id,
                  p.sku, p.name AS product_name, w.code AS warehouse_code, u.username
           FROM inventory_transactions t JOIN products p ON p.id = t.product_id JOIN warehouses w ON w.id = t.warehouse_id
           LEFT JOIN users u ON u.id = t.user_id ORDER BY t.seq DESC LIMIT 12) t",
    )
    .fetch_one(pool)
    .await?;

    let alerts: Value = sqlx::query_scalar(
        "SELECT COALESCE(json_agg(t), '[]'::json) FROM (
           (SELECT CASE WHEN s.on_hand <= 0 THEN 'OUT_OF_STOCK' ELSE 'LOW_STOCK' END AS kind, p.id AS product_id, p.sku, p.name,
                   s.on_hand AS quantity, p.min_stock, NULL::date AS expiry_date, NULL::text AS lot_number
            FROM products p JOIN product_stock_summary s ON s.product_id = p.id
            WHERE p.status = 'ACTIVE' AND s.on_hand <= p.min_stock AND (p.min_stock > 0 OR s.on_hand < 0)
            ORDER BY s.on_hand - p.min_stock LIMIT 15)
           UNION ALL
           (SELECT CASE WHEN l.expiry_date < $1 THEN 'EXPIRED' ELSE 'EXPIRING' END, p.id, p.sku, p.name, sum(b.quantity), p.min_stock, l.expiry_date, l.lot_number
            FROM inventory_lots l JOIN inventory_balances b ON b.lot_id = l.id JOIN products p ON p.id = l.product_id
            WHERE l.expiry_date IS NOT NULL AND l.expiry_date <= $1::date + 30
            GROUP BY p.id, l.id HAVING sum(b.quantity) > 0 ORDER BY l.expiry_date LIMIT 15)
         ) t",
    )
    .bind(today)
    .fetch_one(pool)
    .await?;

    Ok(json!({"kpi": kpi, "movement": movement, "by_category": by_category, "top_moving": top_moving, "recent": recent, "alerts": alerts}))
}

/// Report filters shared by all ledger/document reports.
fn filters(q: &mut QueryBuilder<'_, Postgres>, p: &ListParams, date_col: &str, wh_col: &str, product_alias: &str) {
    if let Some(pat) = p.search_pattern() {
        q.push(format!(" AND ({product_alias}.sku ILIKE ")).push_bind(pat.clone())
         .push(format!(" OR {product_alias}.name ILIKE ")).push_bind(pat).push(")");
    }
    if let Some(w) = p.warehouse_id { q.push(format!(" AND {wh_col} = ")).push_bind(w); }
    if let Some(c) = p.category_id { q.push(format!(" AND {product_alias}.category_id = ")).push_bind(c); }
    if let Some(pid) = p.product_id { q.push(format!(" AND {product_alias}.id = ")).push_bind(pid); }
    if !date_col.is_empty() {
        if let Some(d) = p.date_from { q.push(format!(" AND {date_col} >= ")).push_bind(d); }
        if let Some(d) = p.date_to { q.push(format!(" AND {date_col} <= ")).push_bind(d); }
    }
}

/// Stock balances grouped by product, warehouse, location or lot.
pub async fn stock_balance(pool: &PgPool, p: &ListParams, group: &str) -> AppResult<Page> {
    let (cols, group_by) = match group {
        "product" => ("p.id AS product_id, p.sku, p.name, p.uom, c.name AS category_name, p.min_stock, p.max_stock,
                       sum(b.quantity) AS quantity, sum(b.reserved_quantity) AS reserved, sum(b.quantity * l.unit_cost) AS value",
                      " GROUP BY p.id, c.name"),
        "warehouse" => ("p.id AS product_id, p.sku, p.name, p.uom, c.name AS category_name, w.code AS warehouse_code, w.name AS warehouse_name,
                         sum(b.quantity) AS quantity, sum(b.reserved_quantity) AS reserved, sum(b.quantity * l.unit_cost) AS value",
                        " GROUP BY p.id, c.name, w.id"),
        "location" => ("p.id AS product_id, p.sku, p.name, p.uom, c.name AS category_name, w.code AS warehouse_code, loc.code AS location_code,
                        sum(b.quantity) AS quantity, sum(b.reserved_quantity) AS reserved, sum(b.quantity * l.unit_cost) AS value",
                       " GROUP BY p.id, c.name, w.id, loc.id"),
        "lot" => ("p.id AS product_id, p.sku, p.name, p.uom, c.name AS category_name, w.code AS warehouse_code, loc.code AS location_code,
                   b.location_id, b.lot_id, l.lot_number, l.expiry_date, l.unit_cost, b.quantity, b.reserved_quantity AS reserved, b.quantity * l.unit_cost AS value",
                  ""),
        _ => return Err(validation("Unknown grouping")),
    };
    paged_inner(pool, |q| {
        q.push("SELECT ").push(cols).push(
            " FROM inventory_balances b JOIN products p ON p.id = b.product_id JOIN inventory_lots l ON l.id = b.lot_id
              JOIN warehouses w ON w.id = b.warehouse_id JOIN warehouse_locations loc ON loc.id = b.location_id
              LEFT JOIN product_categories c ON c.id = p.category_id WHERE b.quantity <> 0");
        filters(q, p, "", "b.warehouse_id", "p");
        if let Some(l) = p.location_id { q.push(" AND b.location_id = ").push_bind(l); }
        q.push(group_by);
    }, &p.order_by(&[("sku", "sku"), ("name", "name"), ("quantity", "quantity"), ("value", "value"), ("category_name", "category_name")], "sku"), p)
    .await
}

/// Valuation per product (lot cost × quantity), optionally for one warehouse.
pub async fn valuation(pool: &PgPool, p: &ListParams) -> AppResult<Page> {
    paged_inner(pool, |q| {
        q.push("SELECT p.id AS product_id, p.sku, p.name, p.uom, c.name AS category_name, sum(b.quantity) AS quantity,
                  CASE WHEN sum(b.quantity) <> 0 THEN round(sum(b.quantity * l.unit_cost) / sum(b.quantity), 4) END AS average_cost,
                  sum(b.quantity * l.unit_cost) AS value, p.selling_price, sum(b.quantity) * p.selling_price AS retail_value
                FROM inventory_balances b JOIN products p ON p.id = b.product_id JOIN inventory_lots l ON l.id = b.lot_id
                LEFT JOIN product_categories c ON c.id = p.category_id WHERE b.quantity <> 0");
        filters(q, p, "", "b.warehouse_id", "p");
        q.push(" GROUP BY p.id, c.name");
    }, &p.order_by(&[("sku", "sku"), ("name", "name"), ("quantity", "quantity"), ("value", "value"), ("category_name", "category_name")], "value DESC, sku"), p)
    .await
}

/// Ledger lines (stock movement / product history report).
pub async fn movements(pool: &PgPool, p: &ListParams) -> AppResult<Page> {
    paged_inner(pool, |q| {
        q.push("SELECT t.seq, t.occurred_at, t.txn_date, t.txn_type, p.id AS product_id, p.sku, p.name, p.uom, w.code AS warehouse_code,
                  loc.code AS location_code, l.lot_number, t.quantity, t.balance_after, t.unit_cost, t.quantity * t.unit_cost AS value,
                  t.reference_type, t.reference_id, t.reference_no, t.reason, u.username
                FROM inventory_transactions t JOIN products p ON p.id = t.product_id JOIN warehouses w ON w.id = t.warehouse_id
                JOIN warehouse_locations loc ON loc.id = t.location_id JOIN inventory_lots l ON l.id = t.lot_id
                LEFT JOIN users u ON u.id = t.user_id WHERE true");
        filters(q, p, "t.txn_date", "t.warehouse_id", "p");
        if let Some(tt) = &p.txn_type { q.push(" AND t.txn_type = ").push_bind(tt.clone()); }
        if let Some(l) = p.location_id { q.push(" AND t.location_id = ").push_bind(l); }
    }, &p.order_by(&[("seq", "seq"), ("txn_date", "txn_date"), ("sku", "sku"), ("quantity", "quantity"), ("txn_type", "txn_type")], "seq DESC"), p)
    .await
}

/// Line-level document reports: receipts, issues, transfers, adjustments.
pub async fn document_lines(pool: &PgPool, p: &ListParams, kind: &str) -> AppResult<Page> {
    let (sql, date_col, wh_col) = match kind {
        "receipts" => ("SELECT r.id AS document_id, r.receipt_no AS document_no, r.receipt_date AS document_date, r.status, s.name AS supplier_name,
                          w.code AS warehouse_code, po.po_no, p.sku, p.name, p.uom, loc.code AS location_code, i.lot_number, i.expiry_date,
                          i.expected_quantity, i.quantity, i.unit_cost, i.quantity * i.unit_cost AS amount
                        FROM goods_receipt_items i JOIN goods_receipts r ON r.id = i.goods_receipt_id JOIN products p ON p.id = i.product_id
                        JOIN warehouses w ON w.id = r.warehouse_id JOIN warehouse_locations loc ON loc.id = i.location_id
                        LEFT JOIN suppliers s ON s.id = r.supplier_id LEFT JOIN purchase_orders po ON po.id = r.purchase_order_id WHERE true",
                       "r.receipt_date", "r.warehouse_id"),
        "issues" => ("SELECT g.id AS document_id, g.issue_no AS document_no, g.issue_date AS document_date, g.status, g.recipient, g.department,
                        g.customer, g.reference, g.reason, w.code AS warehouse_code, p.sku, p.name, p.uom, loc.code AS location_code,
                        i.quantity, i.total_cost AS amount
                      FROM goods_issue_items i JOIN goods_issues g ON g.id = i.goods_issue_id JOIN products p ON p.id = i.product_id
                      JOIN warehouses w ON w.id = g.warehouse_id LEFT JOIN warehouse_locations loc ON loc.id = i.location_id WHERE true",
                     "g.issue_date", "g.warehouse_id"),
        "transfers" => ("SELECT t.id AS document_id, t.transfer_no AS document_no, t.transfer_date AS document_date, t.status,
                           sw.code AS source_warehouse_code, sl.code AS source_location_code, dw.code AS destination_warehouse_code,
                           dl.code AS destination_location_code, p.sku, p.name, p.uom, i.quantity
                         FROM stock_transfer_items i JOIN stock_transfers t ON t.id = i.stock_transfer_id JOIN products p ON p.id = i.product_id
                         JOIN warehouses sw ON sw.id = t.source_warehouse_id JOIN warehouses dw ON dw.id = t.destination_warehouse_id
                         LEFT JOIN warehouse_locations sl ON sl.id = i.source_location_id JOIN warehouse_locations dl ON dl.id = i.destination_location_id WHERE true",
                        "t.transfer_date", "t.source_warehouse_id"),
        "adjustments" => ("SELECT a.id AS document_id, a.adjustment_no AS document_no, a.adjustment_date AS document_date, a.status, a.reason_code,
                             a.notes, w.code AS warehouse_code, p.sku, p.name, p.uom, loc.code AS location_code, lt.lot_number, i.quantity_change AS quantity,
                             i.quantity_change * COALESCE(lt.unit_cost, i.unit_cost, p.cost_price) AS amount
                           FROM stock_adjustment_items i JOIN stock_adjustments a ON a.id = i.stock_adjustment_id JOIN products p ON p.id = i.product_id
                           JOIN warehouses w ON w.id = a.warehouse_id JOIN warehouse_locations loc ON loc.id = i.location_id
                           LEFT JOIN inventory_lots lt ON lt.id = i.lot_id WHERE true",
                          "a.adjustment_date", "a.warehouse_id"),
        _ => return Err(validation("Unknown report")),
    };
    let status_col = match kind { "receipts" => "r.status", "issues" => "g.status", "transfers" => "t.status", _ => "a.status" };
    paged_inner(pool, |q| {
        q.push(sql);
        filters(q, p, date_col, wh_col, "p");
        if let Some(s) = &p.status { q.push(format!(" AND {status_col} = ")).push_bind(s.clone()); }
    }, &p.order_by(&[("document_no", "document_no"), ("document_date", "document_date"), ("sku", "sku"), ("quantity", "quantity"), ("amount", "amount")],
                   "document_date DESC, document_no DESC"), p)
    .await
}

/// Low stock (0 < on hand <= minimum) or out of stock (on hand <= 0) products.
pub async fn stock_alerts(pool: &PgPool, p: &ListParams, kind: &str) -> AppResult<Page> {
    let cond = match kind {
        "low" => "s.on_hand > 0 AND s.on_hand <= p.min_stock",
        "out" => "s.on_hand <= 0",
        _ => return Err(validation("Unknown report")),
    };
    paged_inner(pool, |q| {
        q.push("SELECT p.id AS product_id, p.sku, p.name, p.uom, c.name AS category_name, p.min_stock, p.max_stock, s.on_hand,
                  GREATEST(COALESCE(p.max_stock, p.min_stock) - s.on_hand, 0) AS suggested_order,
                  (SELECT max(t.occurred_at) FROM inventory_transactions t WHERE t.product_id = p.id AND t.quantity < 0) AS last_issue_at
                FROM products p LEFT JOIN product_categories c ON c.id = p.category_id
                JOIN LATERAL (SELECT COALESCE(sum(b.quantity),0) AS on_hand FROM inventory_balances b WHERE b.product_id = p.id");
        if let Some(w) = p.warehouse_id { q.push(" AND b.warehouse_id = ").push_bind(w); }
        q.push(") s ON true WHERE p.status = 'ACTIVE' AND ").push(cond);
        let mut p2 = p.clone();
        p2.warehouse_id = None;
        filters(q, &p2, "", "", "p");
    }, &p.order_by(&[("sku", "sku"), ("name", "name"), ("on_hand", "on_hand"), ("category_name", "category_name")], "sku"), p)
    .await
}

/// Lots with stock and their expiry status. `days` limits to lots expiring within N days.
pub async fn lots_expiry(pool: &PgPool, p: &ListParams, days: Option<i64>, today: Option<NaiveDate>) -> AppResult<Page> {
    let today = today.unwrap_or_else(|| Utc::now().date_naive());
    let until = days.map(|d| today + Duration::days(d));
    paged_inner(pool, |q| {
        q.push("SELECT p.id AS product_id, p.sku, p.name, p.uom, l.id AS lot_id, l.lot_number, l.expiry_date, l.received_at, l.unit_cost,
                  w.code AS warehouse_code, loc.code AS location_code, b.quantity, b.quantity * l.unit_cost AS value,
                  (l.expiry_date - ").push_bind(today).push(") AS days_to_expiry,
                  CASE WHEN l.expiry_date IS NULL THEN 'NO_EXPIRY' WHEN l.expiry_date < ").push_bind(today)
         .push(" THEN 'EXPIRED' WHEN l.expiry_date <= ").push_bind(today + Duration::days(30)).push(" THEN 'EXPIRING' ELSE 'OK' END AS expiry_status
                FROM inventory_balances b JOIN inventory_lots l ON l.id = b.lot_id JOIN products p ON p.id = b.product_id
                JOIN warehouses w ON w.id = b.warehouse_id JOIN warehouse_locations loc ON loc.id = b.location_id WHERE b.quantity > 0");
        filters(q, p, "", "b.warehouse_id", "p");
        if let Some(u) = until { q.push(" AND l.expiry_date <= ").push_bind(u); }
    }, &p.order_by(&[("expiry_date", "expiry_date"), ("sku", "sku"), ("lot_number", "lot_number"), ("quantity", "quantity")], "expiry_date NULLS LAST, sku"), p)
    .await
}

/// Reconciliation: balances that disagree with the ledger, and negative balances.
pub async fn integrity_check(pool: &PgPool) -> AppResult<Value> {
    let mismatches: Value = sqlx::query_scalar(
        "SELECT COALESCE(json_agg(t), '[]'::json) FROM (
           SELECT p.sku, w.code AS warehouse_code, loc.code AS location_code, l.lot_number,
                  COALESCE(b.quantity,0) AS balance_quantity, COALESCE(x.ledger_quantity,0) AS ledger_quantity
           FROM (SELECT product_id, location_id, lot_id, sum(quantity) AS ledger_quantity FROM inventory_transactions GROUP BY 1,2,3) x
           FULL JOIN inventory_balances b ON b.product_id = x.product_id AND b.location_id = x.location_id AND b.lot_id = x.lot_id
           JOIN products p ON p.id = COALESCE(b.product_id, x.product_id)
           JOIN warehouse_locations loc ON loc.id = COALESCE(b.location_id, x.location_id)
           JOIN warehouses w ON w.id = loc.warehouse_id
           JOIN inventory_lots l ON l.id = COALESCE(b.lot_id, x.lot_id)
           WHERE COALESCE(b.quantity,0) <> COALESCE(x.ledger_quantity,0) LIMIT 1000) t")
        .fetch_one(pool).await?;
    let negatives: Value = sqlx::query_scalar(
        "SELECT COALESCE(json_agg(t), '[]'::json) FROM (
           SELECT p.sku, p.name, w.code AS warehouse_code, loc.code AS location_code, l.lot_number, b.quantity
           FROM inventory_balances b JOIN products p ON p.id = b.product_id JOIN warehouses w ON w.id = b.warehouse_id
           JOIN warehouse_locations loc ON loc.id = b.location_id JOIN inventory_lots l ON l.id = b.lot_id WHERE b.quantity < 0) t")
        .fetch_one(pool).await?;
    let wh_mismatch: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM inventory_transactions t JOIN warehouse_locations l ON l.id = t.location_id WHERE l.warehouse_id <> t.warehouse_id")
        .fetch_one(pool).await?;
    let db_ok: bool = sqlx::query_scalar("SELECT count(*) = 0 FROM pg_constraint WHERE NOT convalidated AND connamespace = 'public'::regnamespace")
        .fetch_one(pool).await?;
    let ok = mismatches.as_array().is_some_and(|a| a.is_empty()) && wh_mismatch == 0 && db_ok;
    Ok(json!({
        "ok": ok,
        "ledger_mismatches": mismatches,
        "negative_balances": negatives,
        "location_warehouse_mismatches": wh_mismatch,
        "constraints_validated": db_ok,
        "checked_at": Utc::now(),
    }))
}

pub async fn audit_logs(pool: &PgPool, p: &ListParams) -> AppResult<Page> {
    paged_inner(pool, |q| {
        q.push("SELECT a.id, a.occurred_at, a.action, a.entity_type, a.entity_id, a.details, u.username
                FROM audit_logs a LEFT JOIN users u ON u.id = a.user_id WHERE true");
        if let Some(pat) = p.search_pattern() {
            q.push(" AND (a.action ILIKE ").push_bind(pat.clone()).push(" OR a.entity_type ILIKE ").push_bind(pat.clone())
             .push(" OR u.username ILIKE ").push_bind(pat).push(")");
        }
        if let Some(d) = p.date_from { q.push(" AND a.occurred_at >= ").push_bind(d); }
        if let Some(d) = p.date_to { q.push(" AND a.occurred_at < ").push_bind(d + Duration::days(1)); }
    }, &p.order_by(&[("occurred_at", "occurred_at")], "id DESC"), p).await
}

pub async fn login_history(pool: &PgPool, p: &ListParams) -> AppResult<Page> {
    paged_inner(pool, |q| {
        q.push("SELECT h.id, h.occurred_at, h.username, h.success, h.reason FROM login_history h WHERE true");
        if let Some(pat) = p.search_pattern() { q.push(" AND h.username ILIKE ").push_bind(pat); }
        if let Some(d) = p.date_from { q.push(" AND h.occurred_at >= ").push_bind(d); }
        if let Some(d) = p.date_to { q.push(" AND h.occurred_at < ").push_bind(d + Duration::days(1)); }
    }, &p.order_by(&[("occurred_at", "occurred_at"), ("username", "username")], "id DESC"), p).await
}
