//! Master data: categories, warehouses, locations, suppliers, products.

use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::audit;
use crate::auth::CurrentUser;
use crate::common::{self, code, opt, paged, required, ListParams, Page};
use crate::error::{validation, AppError, AppResult};

// ------------------------------------------------------------------ categories
#[derive(Deserialize)]
pub struct CategoryInput {
    pub id: Option<Uuid>,
    pub code: String,
    pub name: String,
    pub parent_id: Option<Uuid>,
}

pub async fn list_categories(pool: &PgPool) -> AppResult<Value> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(json_agg(t ORDER BY t.name), '[]'::json) FROM (
           SELECT c.id, c.code, c.name, c.parent_id,
                  (SELECT count(*) FROM products p WHERE p.category_id = c.id) AS product_count
           FROM product_categories c) t",
    )
    .fetch_one(pool)
    .await?)
}

pub async fn save_category(pool: &PgPool, user: &CurrentUser, input: CategoryInput) -> AppResult<Uuid> {
    let c = code("Category code", &input.code)?;
    let name = required("Category name", &input.name)?;
    if input.parent_id.is_some() && input.parent_id == input.id {
        return Err(validation("A category cannot be its own parent"));
    }
    let mut tx = pool.begin().await?;
    let id: Uuid = match input.id {
        Some(id) => sqlx::query_scalar("UPDATE product_categories SET code=$2, name=$3, parent_id=$4 WHERE id=$1 RETURNING id")
            .bind(id).bind(&c).bind(&name).bind(input.parent_id)
            .fetch_optional(&mut *tx).await?.ok_or_else(|| AppError::NotFound("Category".into()))?,
        None => sqlx::query_scalar("INSERT INTO product_categories (code, name, parent_id) VALUES ($1,$2,$3) RETURNING id")
            .bind(&c).bind(&name).bind(input.parent_id)
            .fetch_one(&mut *tx).await?,
    };
    audit::log(&mut tx, Some(user.id), if input.id.is_some() { "UPDATE" } else { "CREATE" }, "category", Some(id.to_string()), json!({"code": c, "name": name})).await?;
    tx.commit().await?;
    Ok(id)
}

pub async fn delete_category(pool: &PgPool, user: &CurrentUser, id: Uuid) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    let n = sqlx::query("DELETE FROM product_categories WHERE id = $1").bind(id).execute(&mut *tx).await?.rows_affected();
    if n == 0 {
        return Err(AppError::NotFound("Category".into()));
    }
    audit::log(&mut tx, Some(user.id), "DELETE", "category", Some(id.to_string()), json!({})).await?;
    tx.commit().await?;
    Ok(())
}

// ------------------------------------------------------------------ warehouses
#[derive(Deserialize)]
pub struct WarehouseInput {
    pub id: Option<Uuid>,
    pub code: String,
    pub name: String,
    pub address: Option<String>,
    pub manager: Option<String>,
    pub phone: Option<String>,
    pub status: Option<String>,
}

pub async fn list_warehouses(pool: &PgPool) -> AppResult<Value> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(json_agg(t ORDER BY t.code), '[]'::json) FROM (
           SELECT w.*,
             (SELECT count(*) FROM warehouse_locations l WHERE l.warehouse_id = w.id) AS location_count,
             (SELECT COALESCE(sum(b.quantity),0) FROM inventory_balances b WHERE b.warehouse_id = w.id) AS total_quantity,
             (SELECT COALESCE(sum(b.quantity * lt.unit_cost),0) FROM inventory_balances b JOIN inventory_lots lt ON lt.id = b.lot_id
               WHERE b.warehouse_id = w.id) AS total_value
           FROM warehouses w) t",
    )
    .fetch_one(pool)
    .await?)
}

/// Creating a warehouse also creates its default location (code `DEFAULT`).
pub async fn save_warehouse(pool: &PgPool, user: &CurrentUser, w: WarehouseInput) -> AppResult<Uuid> {
    let c = code("Warehouse code", &w.code)?;
    let name = required("Warehouse name", &w.name)?;
    let status = common::status(&w.status, &["ACTIVE", "INACTIVE"], "ACTIVE")?;
    let mut tx = pool.begin().await?;
    let id: Uuid = match w.id {
        Some(id) => sqlx::query_scalar(
            "UPDATE warehouses SET code=$2, name=$3, address=$4, manager=$5, phone=$6, status=$7, updated_at=now()
             WHERE id=$1 RETURNING id")
            .bind(id).bind(&c).bind(&name).bind(opt(&w.address)).bind(opt(&w.manager)).bind(opt(&w.phone)).bind(&status)
            .fetch_optional(&mut *tx).await?.ok_or_else(|| AppError::NotFound("Warehouse".into()))?,
        None => {
            let id: Uuid = sqlx::query_scalar(
                "INSERT INTO warehouses (code, name, address, manager, phone, status) VALUES ($1,$2,$3,$4,$5,$6) RETURNING id")
                .bind(&c).bind(&name).bind(opt(&w.address)).bind(opt(&w.manager)).bind(opt(&w.phone)).bind(&status)
                .fetch_one(&mut *tx).await?;
            sqlx::query("INSERT INTO warehouse_locations (warehouse_id, code, name, is_default) VALUES ($1,'DEFAULT','Default location',true)")
                .bind(id).execute(&mut *tx).await?;
            id
        }
    };
    audit::log(&mut tx, Some(user.id), if w.id.is_some() { "UPDATE" } else { "CREATE" }, "warehouse", Some(id.to_string()), json!({"code": c, "name": name, "status": status})).await?;
    tx.commit().await?;
    Ok(id)
}

#[derive(Deserialize)]
pub struct LocationInput {
    pub id: Option<Uuid>,
    pub warehouse_id: Uuid,
    pub code: String,
    pub name: Option<String>,
    pub zone: Option<String>,
    pub rack: Option<String>,
    pub shelf: Option<String>,
    pub bin: Option<String>,
    pub capacity: Option<Decimal>,
    pub status: Option<String>,
}

pub async fn list_locations(pool: &PgPool, warehouse_id: Uuid) -> AppResult<Value> {
    common::list_json(
        pool,
        "SELECT l.*, COALESCE((SELECT sum(b.quantity) FROM inventory_balances b WHERE b.location_id = l.id),0) AS quantity
         FROM warehouse_locations l WHERE l.warehouse_id = $1 ORDER BY l.is_default DESC, l.code",
        warehouse_id,
    )
    .await
}

pub async fn save_location(pool: &PgPool, user: &CurrentUser, l: LocationInput) -> AppResult<Uuid> {
    let c = code("Location code", &l.code)?;
    let status = common::status(&l.status, &["ACTIVE", "INACTIVE"], "ACTIVE")?;
    if l.capacity.is_some_and(|c| c < Decimal::ZERO) {
        return Err(validation("Capacity cannot be negative"));
    }
    let mut tx = pool.begin().await?;
    let id: Uuid = match l.id {
        Some(id) => {
            let is_default: bool = sqlx::query_scalar("SELECT is_default FROM warehouse_locations WHERE id=$1 AND warehouse_id=$2")
                .bind(id).bind(l.warehouse_id).fetch_optional(&mut *tx).await?.ok_or_else(|| AppError::NotFound("Location".into()))?;
            if is_default && status != "ACTIVE" {
                return Err(validation("The default location cannot be deactivated"));
            }
            sqlx::query_scalar(
                "UPDATE warehouse_locations SET code=$2, name=$3, zone=$4, rack=$5, shelf=$6, bin=$7, capacity=$8, status=$9, updated_at=now()
                 WHERE id=$1 RETURNING id")
                .bind(id).bind(&c).bind(opt(&l.name)).bind(opt(&l.zone)).bind(opt(&l.rack)).bind(opt(&l.shelf)).bind(opt(&l.bin)).bind(l.capacity).bind(&status)
                .fetch_one(&mut *tx).await?
        }
        None => sqlx::query_scalar(
            "INSERT INTO warehouse_locations (warehouse_id, code, name, zone, rack, shelf, bin, capacity, status)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9) RETURNING id")
            .bind(l.warehouse_id).bind(&c).bind(opt(&l.name)).bind(opt(&l.zone)).bind(opt(&l.rack)).bind(opt(&l.shelf)).bind(opt(&l.bin)).bind(l.capacity).bind(&status)
            .fetch_one(&mut *tx).await?,
    };
    audit::log(&mut tx, Some(user.id), if l.id.is_some() { "UPDATE" } else { "CREATE" }, "location", Some(id.to_string()), json!({"code": c})).await?;
    tx.commit().await?;
    Ok(id)
}

// ------------------------------------------------------------------ suppliers
#[derive(Deserialize)]
pub struct SupplierInput {
    pub id: Option<Uuid>,
    pub code: String,
    pub name: String,
    pub contact_person: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub address: Option<String>,
    pub tax_id: Option<String>,
    pub payment_terms: Option<String>,
    pub notes: Option<String>,
    pub status: Option<String>,
}

pub async fn list_suppliers(pool: &PgPool, p: &ListParams) -> AppResult<Page> {
    let pattern = p.search_pattern();
    let status = p.status.clone();
    paged(
        pool,
        "s.*",
        |q| {
            q.push("FROM suppliers s WHERE true");
            if let Some(pat) = &pattern {
                q.push(" AND (s.code ILIKE ").push_bind(pat.clone())
                    .push(" OR s.name ILIKE ").push_bind(pat.clone())
                    .push(" OR s.phone ILIKE ").push_bind(pat.clone())
                    .push(" OR s.email ILIKE ").push_bind(pat.clone()).push(")");
            }
            if let Some(s) = &status {
                q.push(" AND s.status = ").push_bind(s.clone());
            }
        },
        &p.order_by(&[("code", "s.code"), ("name", "s.name"), ("created_at", "s.created_at")], "s.code"),
        p,
    )
    .await
}

pub async fn get_supplier(pool: &PgPool, id: Uuid) -> AppResult<Value> {
    let supplier = common::one_json(pool, "SELECT * FROM suppliers WHERE id = $1", id)
        .await?
        .ok_or_else(|| AppError::NotFound("Supplier".into()))?;
    let orders = common::list_json(pool,
        "SELECT id, po_no, order_date, expected_date, status, total_amount FROM purchase_orders WHERE supplier_id = $1 ORDER BY order_date DESC, po_no DESC LIMIT 200", id).await?;
    let receipts = common::list_json(pool,
        "SELECT r.id, r.receipt_no, r.receipt_date, r.status,
           (SELECT COALESCE(sum(i.quantity * i.unit_cost),0) FROM goods_receipt_items i WHERE i.goods_receipt_id = r.id) AS total_amount
         FROM goods_receipts r WHERE r.supplier_id = $1 ORDER BY r.receipt_date DESC, r.receipt_no DESC LIMIT 200", id).await?;
    Ok(json!({"supplier": supplier, "purchase_orders": orders, "receipts": receipts}))
}

pub async fn save_supplier(pool: &PgPool, user: &CurrentUser, s: SupplierInput) -> AppResult<Uuid> {
    let c = code("Supplier code", &s.code)?;
    let name = required("Supplier name", &s.name)?;
    let status = common::status(&s.status, &["ACTIVE", "INACTIVE"], "ACTIVE")?;
    if let Some(e) = opt(&s.email) {
        if !e.contains('@') {
            return Err(validation("Invalid email address"));
        }
    }
    let mut tx = pool.begin().await?;
    let id: Uuid = match s.id {
        Some(id) => sqlx::query_scalar(
            "UPDATE suppliers SET code=$2, name=$3, contact_person=$4, phone=$5, email=$6, address=$7, tax_id=$8, payment_terms=$9, notes=$10, status=$11, updated_at=now()
             WHERE id=$1 RETURNING id")
            .bind(id).bind(&c).bind(&name).bind(opt(&s.contact_person)).bind(opt(&s.phone)).bind(opt(&s.email)).bind(opt(&s.address))
            .bind(opt(&s.tax_id)).bind(opt(&s.payment_terms)).bind(opt(&s.notes)).bind(&status)
            .fetch_optional(&mut *tx).await?.ok_or_else(|| AppError::NotFound("Supplier".into()))?,
        None => sqlx::query_scalar(
            "INSERT INTO suppliers (code, name, contact_person, phone, email, address, tax_id, payment_terms, notes, status)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) RETURNING id")
            .bind(&c).bind(&name).bind(opt(&s.contact_person)).bind(opt(&s.phone)).bind(opt(&s.email)).bind(opt(&s.address))
            .bind(opt(&s.tax_id)).bind(opt(&s.payment_terms)).bind(opt(&s.notes)).bind(&status)
            .fetch_one(&mut *tx).await?,
    };
    audit::log(&mut tx, Some(user.id), if s.id.is_some() { "UPDATE" } else { "CREATE" }, "supplier", Some(id.to_string()), json!({"code": c, "name": name})).await?;
    tx.commit().await?;
    Ok(id)
}

pub async fn delete_supplier(pool: &PgPool, user: &CurrentUser, id: Uuid) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    let n = sqlx::query("DELETE FROM suppliers WHERE id = $1").bind(id).execute(&mut *tx).await?.rows_affected();
    if n == 0 {
        return Err(AppError::NotFound("Supplier".into()));
    }
    audit::log(&mut tx, Some(user.id), "DELETE", "supplier", Some(id.to_string()), json!({})).await?;
    tx.commit().await?;
    Ok(())
}

// ------------------------------------------------------------------ products
#[derive(Deserialize, Clone)]
pub struct ProductInput {
    pub id: Option<Uuid>,
    pub sku: String,
    pub barcode: Option<String>,
    pub name: String,
    pub description: Option<String>,
    pub category_id: Option<Uuid>,
    pub uom: Option<String>,
    #[serde(default)]
    pub cost_price: Decimal,
    #[serde(default)]
    pub selling_price: Decimal,
    #[serde(default)]
    pub min_stock: Decimal,
    pub max_stock: Option<Decimal>,
    pub default_location_id: Option<Uuid>,
    #[serde(default)]
    pub track_lots: bool,
    #[serde(default)]
    pub track_expiry: bool,
    pub status: Option<String>,
}

const PRODUCT_SELECT: &str = "p.id, p.sku, p.barcode, p.name, p.description, p.category_id, c.name AS category_name, p.uom,
    p.cost_price, p.selling_price, p.min_stock, p.max_stock, p.default_location_id,
    dl.code AS default_location_code, dw.code AS default_warehouse_code,
    p.track_lots, p.track_expiry, p.status, p.created_at, p.updated_at,
    s.on_hand, s.reserved, s.stock_value,
    CASE WHEN s.on_hand <= 0 THEN 'OUT' WHEN s.on_hand <= p.min_stock THEN 'LOW'
         WHEN p.max_stock IS NOT NULL AND s.on_hand > p.max_stock THEN 'OVER' ELSE 'OK' END AS stock_status";

const PRODUCT_FROM: &str = "FROM products p
    LEFT JOIN product_categories c ON c.id = p.category_id
    LEFT JOIN warehouse_locations dl ON dl.id = p.default_location_id
    LEFT JOIN warehouses dw ON dw.id = dl.warehouse_id
    LEFT JOIN LATERAL (
        SELECT COALESCE(sum(b.quantity),0) AS on_hand, COALESCE(sum(b.reserved_quantity),0) AS reserved,
               COALESCE(sum(b.quantity * l.unit_cost),0) AS stock_value
        FROM inventory_balances b JOIN inventory_lots l ON l.id = b.lot_id
        WHERE b.product_id = p.id";

pub async fn list_products(pool: &PgPool, p: &ListParams) -> AppResult<Page> {
    let pattern = p.search_pattern();
    let exact = p.search.as_deref().map(str::trim).map(String::from);
    let p2 = p.clone();
    paged(
        pool,
        PRODUCT_SELECT,
        |q| {
            q.push(PRODUCT_FROM);
            if let Some(w) = p2.warehouse_id {
                q.push(" AND b.warehouse_id = ").push_bind(w);
            }
            q.push(") s ON true WHERE true");
            if let Some(pat) = &pattern {
                q.push(" AND (p.sku ILIKE ").push_bind(pat.clone())
                    .push(" OR p.name ILIKE ").push_bind(pat.clone())
                    .push(" OR p.barcode = ").push_bind(exact.clone().unwrap_or_default())
                    .push(")");
            }
            if let Some(c) = p2.category_id {
                q.push(" AND p.category_id = ").push_bind(c);
            }
            if let Some(s) = &p2.status {
                q.push(" AND p.status = ").push_bind(s.clone());
            }
            match p2.stock_status.as_deref() {
                Some("OUT") => { q.push(" AND s.on_hand <= 0"); }
                Some("LOW") => { q.push(" AND s.on_hand > 0 AND s.on_hand <= p.min_stock"); }
                Some("OK") => { q.push(" AND s.on_hand > p.min_stock"); }
                Some("OVER") => { q.push(" AND p.max_stock IS NOT NULL AND s.on_hand > p.max_stock"); }
                _ => {}
            }
        },
        &p.order_by(
            &[("sku", "p.sku"), ("name", "p.name"), ("category_name", "c.name"), ("on_hand", "s.on_hand"),
              ("cost_price", "p.cost_price"), ("selling_price", "p.selling_price"), ("stock_value", "s.stock_value"),
              ("updated_at", "p.updated_at"), ("created_at", "p.created_at")],
            "p.sku",
        ),
        p,
    )
    .await
}

pub async fn get_product(pool: &PgPool, id: Uuid) -> AppResult<Value> {
    let product = common::one_json(pool, &format!("SELECT {PRODUCT_SELECT} {PRODUCT_FROM}) s ON true WHERE p.id = $1"), id)
        .await?
        .ok_or_else(|| AppError::NotFound("Product".into()))?;
    let balances = common::list_json(pool,
        "SELECT w.code AS warehouse_code, w.name AS warehouse_name, l.code AS location_code, lt.lot_number, lt.expiry_date,
                b.quantity, b.reserved_quantity, lt.unit_cost, b.warehouse_id, b.location_id, b.lot_id
         FROM inventory_balances b JOIN warehouses w ON w.id = b.warehouse_id JOIN warehouse_locations l ON l.id = b.location_id
         JOIN inventory_lots lt ON lt.id = b.lot_id
         WHERE b.product_id = $1 AND b.quantity <> 0 ORDER BY w.code, l.code, lt.expiry_date NULLS LAST, lt.received_at", id).await?;
    let history = common::list_json(pool,
        "SELECT t.seq, t.occurred_at, t.txn_date, t.txn_type, t.quantity, t.balance_after, t.unit_cost, t.reference_type, t.reference_id,
                t.reference_no, t.reason, w.code AS warehouse_code, l.code AS location_code, lt.lot_number, u.username
         FROM inventory_transactions t JOIN warehouses w ON w.id = t.warehouse_id JOIN warehouse_locations l ON l.id = t.location_id
         JOIN inventory_lots lt ON lt.id = t.lot_id LEFT JOIN users u ON u.id = t.user_id
         WHERE t.product_id = $1 ORDER BY t.seq DESC LIMIT 500", id).await?;
    Ok(json!({"product": product, "balances": balances, "history": history}))
}

fn validate_product(p: &ProductInput) -> AppResult<(String, String, String, String)> {
    let sku = code("SKU", &p.sku)?;
    let name = required("Product name", &p.name)?;
    let uom = p.uom.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("PCS").to_uppercase();
    let status = common::status(&p.status, &["ACTIVE", "INACTIVE", "DISCONTINUED"], "ACTIVE")?;
    if p.cost_price < Decimal::ZERO || p.selling_price < Decimal::ZERO {
        return Err(validation("Prices cannot be negative"));
    }
    if p.min_stock < Decimal::ZERO {
        return Err(validation("Minimum stock cannot be negative"));
    }
    if let Some(max) = p.max_stock {
        if max < p.min_stock {
            return Err(validation("Maximum stock must be greater than or equal to minimum stock"));
        }
    }
    if let Some(b) = opt(&p.barcode) {
        if b.len() > 64 || b.chars().any(char::is_whitespace) {
            return Err(validation("Barcode must not contain spaces (max 64 characters)"));
        }
    }
    Ok((sku, name, uom, status))
}

pub async fn save_product(pool: &PgPool, user: &CurrentUser, p: ProductInput) -> AppResult<Uuid> {
    let mut tx = pool.begin().await?;
    let id = save_product_tx(&mut tx, user, &p).await?;
    tx.commit().await?;
    Ok(id)
}

pub async fn save_product_tx(tx: &mut sqlx::PgConnection, user: &CurrentUser, p: &ProductInput) -> AppResult<Uuid> {
    let (sku, name, uom, status) = validate_product(p)?;
    let id: Uuid = match p.id {
        Some(id) => {
            // lot tracking cannot be switched off while stock exists in named lots
            sqlx::query_scalar(
                "UPDATE products SET sku=$2, barcode=$3, name=$4, description=$5, category_id=$6, uom=$7, cost_price=$8, selling_price=$9,
                   min_stock=$10, max_stock=$11, default_location_id=$12, track_lots=$13, track_expiry=$14, status=$15, updated_at=now()
                 WHERE id=$1 RETURNING id")
                .bind(id).bind(&sku).bind(opt(&p.barcode)).bind(&name).bind(opt(&p.description)).bind(p.category_id).bind(&uom)
                .bind(p.cost_price).bind(p.selling_price).bind(p.min_stock).bind(p.max_stock).bind(p.default_location_id)
                .bind(p.track_lots).bind(p.track_expiry).bind(&status)
                .fetch_optional(&mut *tx).await?.ok_or_else(|| AppError::NotFound("Product".into()))?
        }
        None => sqlx::query_scalar(
            "INSERT INTO products (sku, barcode, name, description, category_id, uom, cost_price, selling_price, min_stock, max_stock,
               default_location_id, track_lots, track_expiry, status)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14) RETURNING id")
            .bind(&sku).bind(opt(&p.barcode)).bind(&name).bind(opt(&p.description)).bind(p.category_id).bind(&uom)
            .bind(p.cost_price).bind(p.selling_price).bind(p.min_stock).bind(p.max_stock).bind(p.default_location_id)
            .bind(p.track_lots).bind(p.track_expiry).bind(&status)
            .fetch_one(&mut *tx).await?,
    };
    audit::log(tx, Some(user.id), if p.id.is_some() { "UPDATE" } else { "CREATE" }, "product", Some(id.to_string()),
        json!({"sku": sku, "name": name, "cost_price": p.cost_price, "selling_price": p.selling_price, "status": status})).await?;
    Ok(id)
}

/// Products with any stock history cannot be deleted (ledger integrity); deactivate them instead.
pub async fn delete_product(pool: &PgPool, user: &CurrentUser, id: Uuid) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    let used: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM inventory_transactions WHERE product_id = $1)
             OR EXISTS(SELECT 1 FROM purchase_order_items WHERE product_id = $1)
             OR EXISTS(SELECT 1 FROM goods_receipt_items WHERE product_id = $1)
             OR EXISTS(SELECT 1 FROM goods_issue_items WHERE product_id = $1)
             OR EXISTS(SELECT 1 FROM stock_transfer_items WHERE product_id = $1)",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if used {
        return Err(AppError::Conflict(
            "This product has stock history or is used in documents. Set its status to Inactive or Discontinued instead.".into(),
        ));
    }
    sqlx::query("DELETE FROM inventory_lots WHERE product_id = $1").bind(id).execute(&mut *tx).await?;
    let n = sqlx::query("DELETE FROM products WHERE id = $1").bind(id).execute(&mut *tx).await?.rows_affected();
    if n == 0 {
        return Err(AppError::NotFound("Product".into()));
    }
    audit::log(&mut tx, Some(user.id), "DELETE", "product", Some(id.to_string()), json!({})).await?;
    tx.commit().await?;
    Ok(())
}

/// Lookup used by document line editors and the barcode scanner field.
pub async fn lookup_products(pool: &PgPool, term: &str, warehouse_id: Option<Uuid>) -> AppResult<Value> {
    let t = term.trim();
    let pattern = format!("%{}%", t.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(json_agg(t), '[]'::json) FROM (
           SELECT p.id, p.sku, p.barcode, p.name, p.uom, p.cost_price, p.selling_price, p.track_lots, p.track_expiry,
                  p.default_location_id,
                  COALESCE((SELECT sum(b.quantity) FROM inventory_balances b WHERE b.product_id = p.id
                            AND ($3::uuid IS NULL OR b.warehouse_id = $3)),0) AS on_hand
           FROM products p
           WHERE p.status = 'ACTIVE' AND (p.barcode = $1 OR lower(p.sku) = lower($1) OR p.sku ILIKE $2 OR p.name ILIKE $2)
           ORDER BY (p.barcode = $1 OR lower(p.sku) = lower($1)) DESC, p.sku
           LIMIT 20) t",
    )
    .bind(t)
    .bind(pattern)
    .bind(warehouse_id)
    .fetch_one(pool)
    .await?)
}
