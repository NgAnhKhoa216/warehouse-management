//! Inventory ledger engine. This is the ONLY code that changes `inventory_balances`.
//!
//! Every posting runs inside one PostgreSQL transaction:
//!   1. `lock_products` takes transaction-scoped advisory locks on every product touched,
//!      in sorted order (no deadlocks between documents touching the same products);
//!   2. balance rows are read `FOR UPDATE` and modified;
//!   3. each change appends a row to `inventory_transactions` with the resulting balance.
//! If any step fails the whole document posting rolls back.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Serialize;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::error::{validation, AppError, AppResult};

/// Context shared by all movements of one document.
#[derive(Clone)]
pub struct Posting<'a> {
    pub txn_date: NaiveDate,
    pub reference_type: &'a str,
    pub reference_id: Uuid,
    pub reference_no: &'a str,
    pub user_id: Option<Uuid>,
}

pub async fn lock_products(conn: &mut PgConnection, product_ids: &[Uuid]) -> AppResult<()> {
    let mut ids = product_ids.to_vec();
    ids.sort();
    ids.dedup();
    for id in ids {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('wms.product.' || $1::text, 0))")
            .bind(id)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
pub struct Allocation {
    pub location_id: Uuid,
    pub lot_id: Uuid,
    pub quantity: Decimal,
    pub unit_cost: Decimal,
}

/// Adds (positive) or removes (negative) `qty` on one balance row and writes the ledger entry.
/// Returns the new balance. Caller must hold the product lock.
#[allow(clippy::too_many_arguments)]
pub async fn apply(
    conn: &mut PgConnection,
    p: &Posting<'_>,
    txn_type: &str,
    product_id: Uuid,
    warehouse_id: Uuid,
    location_id: Uuid,
    lot_id: Uuid,
    qty: Decimal,
    unit_cost: Decimal,
    reason: Option<&str>,
) -> AppResult<Decimal> {
    if qty.is_zero() {
        return Err(validation("Quantity must not be zero"));
    }
    let balance: Decimal = sqlx::query_scalar(
        "INSERT INTO inventory_balances (product_id, warehouse_id, location_id, lot_id, quantity)
         VALUES ($1,$2,$3,$4,$5)
         ON CONFLICT (product_id, location_id, lot_id)
         DO UPDATE SET quantity = inventory_balances.quantity + EXCLUDED.quantity, updated_at = now()
         RETURNING quantity",
    )
    .bind(product_id)
    .bind(warehouse_id)
    .bind(location_id)
    .bind(lot_id)
    .bind(qty)
    .fetch_one(&mut *conn)
    .await?;
    sqlx::query(
        "INSERT INTO inventory_transactions
           (txn_date, txn_type, product_id, warehouse_id, location_id, lot_id, quantity, balance_after,
            unit_cost, reference_type, reference_id, reference_no, reason, user_id)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)",
    )
    .bind(p.txn_date)
    .bind(txn_type)
    .bind(product_id)
    .bind(warehouse_id)
    .bind(location_id)
    .bind(lot_id)
    .bind(qty)
    .bind(balance)
    .bind(unit_cost)
    .bind(p.reference_type)
    .bind(p.reference_id)
    .bind(p.reference_no)
    .bind(reason)
    .bind(p.user_id)
    .execute(&mut *conn)
    .await?;
    Ok(balance)
}

/// Checks that `location_id` belongs to `warehouse_id` and is active.
pub async fn ensure_location(conn: &mut PgConnection, warehouse_id: Uuid, location_id: Uuid) -> AppResult<()> {
    let ok: Option<bool> = sqlx::query_scalar(
        "SELECT status = 'ACTIVE' FROM warehouse_locations WHERE id = $1 AND warehouse_id = $2",
    )
    .bind(location_id)
    .bind(warehouse_id)
    .fetch_optional(&mut *conn)
    .await?;
    match ok {
        Some(true) => Ok(()),
        Some(false) => Err(validation("The storage location is inactive")),
        None => Err(validation("The storage location does not belong to the selected warehouse")),
    }
}

pub async fn default_location(conn: &mut PgConnection, warehouse_id: Uuid) -> AppResult<Uuid> {
    sqlx::query_scalar("SELECT id FROM warehouse_locations WHERE warehouse_id = $1 AND is_default")
        .bind(warehouse_id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| validation("Warehouse has no default location"))
}

/// Finds or creates a lot. When the lot exists, its unit cost becomes the weighted average
/// of the stock already in that lot and the incoming quantity.
#[allow(clippy::too_many_arguments)]
pub async fn upsert_lot(
    conn: &mut PgConnection,
    product_id: Uuid,
    lot_number: &str,
    expiry: Option<NaiveDate>,
    unit_cost: Decimal,
    incoming_qty: Decimal,
    source_type: &str,
    source_id: Uuid,
) -> AppResult<Uuid> {
    let existing: Option<(Uuid, Option<NaiveDate>, Decimal)> = sqlx::query_as(
        "SELECT id, expiry_date, unit_cost FROM inventory_lots WHERE product_id = $1 AND lot_number = $2 FOR UPDATE",
    )
    .bind(product_id)
    .bind(lot_number)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some((id, old_expiry, old_cost)) = existing {
        if expiry.is_some() && old_expiry.is_some() && expiry != old_expiry {
            return Err(validation(format!(
                "Lot {lot_number} already exists with expiry date {}",
                old_expiry.map(|d| d.to_string()).unwrap_or_default()
            )));
        }
        let on_hand: Decimal = sqlx::query_scalar(
            "SELECT COALESCE(SUM(quantity),0) FROM inventory_balances WHERE lot_id = $1 AND quantity > 0",
        )
        .bind(id)
        .fetch_one(&mut *conn)
        .await?;
        let total = on_hand + incoming_qty;
        let new_cost = if total > Decimal::ZERO {
            ((on_hand * old_cost + incoming_qty * unit_cost) / total).round_dp(4)
        } else {
            unit_cost
        };
        sqlx::query("UPDATE inventory_lots SET unit_cost = $2, expiry_date = COALESCE(expiry_date, $3) WHERE id = $1")
            .bind(id)
            .bind(new_cost)
            .bind(expiry)
            .execute(&mut *conn)
            .await?;
        return Ok(id);
    }
    let id = sqlx::query_scalar(
        "INSERT INTO inventory_lots (product_id, lot_number, expiry_date, unit_cost, source_type, source_id)
         VALUES ($1,$2,$3,$4,$5,$6) RETURNING id",
    )
    .bind(product_id)
    .bind(lot_number)
    .bind(expiry)
    .bind(unit_cost)
    .bind(source_type)
    .bind(source_id)
    .fetch_one(&mut *conn)
    .await?;
    Ok(id)
}

pub struct OutRequest {
    pub product_id: Uuid,
    pub warehouse_id: Uuid,
    pub location_id: Option<Uuid>,
    pub lot_id: Option<Uuid>,
    pub quantity: Decimal,
    pub allow_negative: bool,
}

/// Chooses which balance rows a removal comes from: FEFO/FIFO (earliest expiry first,
/// then oldest receipt). Rows are locked FOR UPDATE. Does not modify anything.
/// When `allow_negative` is set and stock is short, the remainder is charged to the newest
/// lot at the location (or the warehouse default location), driving it below zero.
pub async fn allocate_out(conn: &mut PgConnection, req: &OutRequest) -> AppResult<Vec<Allocation>> {
    if req.quantity <= Decimal::ZERO {
        return Err(validation("Quantity must be greater than zero"));
    }
    let rows: Vec<(Uuid, Uuid, Decimal, Decimal)> = sqlx::query_as(
        "SELECT b.location_id, b.lot_id, b.quantity - b.reserved_quantity, l.unit_cost
         FROM inventory_balances b JOIN inventory_lots l ON l.id = b.lot_id
         WHERE b.product_id = $1 AND b.warehouse_id = $2
           AND ($3::uuid IS NULL OR b.location_id = $3)
           AND ($4::uuid IS NULL OR b.lot_id = $4)
         ORDER BY l.expiry_date NULLS LAST, l.received_at, l.lot_number, b.location_id
         FOR UPDATE OF b",
    )
    .bind(req.product_id)
    .bind(req.warehouse_id)
    .bind(req.location_id)
    .bind(req.lot_id)
    .fetch_all(&mut *conn)
    .await?;

    let mut remaining = req.quantity;
    let mut out = Vec::new();
    for (location_id, lot_id, available, unit_cost) in &rows {
        if remaining.is_zero() {
            break;
        }
        if *available <= Decimal::ZERO {
            continue;
        }
        let take = remaining.min(*available);
        out.push(Allocation { location_id: *location_id, lot_id: *lot_id, quantity: take, unit_cost: *unit_cost });
        remaining -= take;
    }
    if remaining > Decimal::ZERO {
        if !req.allow_negative {
            let available = req.quantity - remaining;
            let (sku, name): (String, String) = sqlx::query_as("SELECT sku, name FROM products WHERE id = $1")
                .bind(req.product_id)
                .fetch_one(&mut *conn)
                .await?;
            return Err(AppError::InsufficientStock(format!(
                "Not enough stock for {sku} ({name}): requested {}, available {}",
                req.quantity.normalize(),
                available.normalize()
            )));
        }
        // Negative stock authorised: charge the shortfall to the last candidate row, or create one.
        let (location_id, lot_id, unit_cost) = match rows.last() {
            Some((loc, lot, _, cost)) => (*loc, *lot, *cost),
            None => {
                let location_id = match req.location_id {
                    Some(l) => l,
                    None => default_location(conn, req.warehouse_id).await?,
                };
                let lot_id = match req.lot_id {
                    Some(l) => l,
                    None => {
                        let cost: Decimal = sqlx::query_scalar("SELECT cost_price FROM products WHERE id = $1")
                            .bind(req.product_id)
                            .fetch_one(&mut *conn)
                            .await?;
                        upsert_lot(conn, req.product_id, "UNALLOCATED", None, cost, Decimal::ZERO, "NEGATIVE", req.product_id)
                            .await?
                    }
                };
                let cost: Decimal = sqlx::query_scalar("SELECT unit_cost FROM inventory_lots WHERE id = $1")
                    .bind(lot_id)
                    .fetch_one(&mut *conn)
                    .await?;
                (location_id, lot_id, cost)
            }
        };
        match out.iter_mut().find(|a| a.location_id == location_id && a.lot_id == lot_id) {
            Some(a) => a.quantity += remaining,
            None => out.push(Allocation { location_id, lot_id, quantity: remaining, unit_cost }),
        }
    }
    Ok(out)
}

/// Removes stock (FIFO) and records ledger rows. Returns the allocations used.
pub async fn remove(
    conn: &mut PgConnection,
    p: &Posting<'_>,
    txn_type: &str,
    req: &OutRequest,
    reason: Option<&str>,
) -> AppResult<Vec<Allocation>> {
    let allocs = allocate_out(conn, req).await?;
    for a in &allocs {
        apply(conn, p, txn_type, req.product_id, req.warehouse_id, a.location_id, a.lot_id, -a.quantity, a.unit_cost, reason)
            .await?;
    }
    Ok(allocs)
}

/// Whether the current user may drive stock below zero: needs both the global setting and the permission.
pub async fn negative_allowed(conn: &mut PgConnection, user: &crate::auth::CurrentUser) -> AppResult<bool> {
    let s: crate::settings::InventorySettings = crate::settings::get(&mut *conn, "inventory").await?;
    Ok(s.allow_negative_stock && user.has("inventory.negative"))
}
