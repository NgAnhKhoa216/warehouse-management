//! Integration tests against a real PostgreSQL server. Each test gets a fresh database
//! (sqlx::test) with all migrations applied. Requires DATABASE_URL pointing at a role with CREATEDB.

use std::str::FromStr;

use chrono::{Duration, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;
use wms_core::auth::{self, CurrentUser, SetupRequest};
use wms_core::error::AppError;
use wms_core::*;

fn d(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

fn today() -> NaiveDate {
    Utc::now().date_naive()
}

async fn admin(pool: &PgPool) -> CurrentUser {
    auth::initial_setup(pool, &SetupRequest {
        username: "admin".into(), full_name: "Admin".into(), password: "Admin1234".into(), company_name: None,
    }).await.unwrap()
}

struct Fixture {
    user: CurrentUser,
    wh: Uuid,
    loc_a: Uuid,
    loc_b: Uuid,
    product: Uuid,
}

async fn fixture(pool: &PgPool) -> Fixture {
    let user = admin(pool).await;
    let wh = master::save_warehouse(pool, &user, master::WarehouseInput {
        id: None, code: "WH1".into(), name: "Main".into(), address: None, manager: None, phone: None, status: None }).await.unwrap();
    let loc = |code: &str| master::LocationInput {
        id: None, warehouse_id: wh, code: code.into(), name: None, zone: None, rack: None, shelf: None, bin: None, capacity: None, status: None };
    let loc_a = master::save_location(pool, &user, loc("A-01")).await.unwrap();
    let loc_b = master::save_location(pool, &user, loc("B-01")).await.unwrap();
    let product = new_product(pool, &user, "SKU-1", false).await;
    Fixture { user, wh, loc_a, loc_b, product }
}

async fn new_product(pool: &PgPool, user: &CurrentUser, sku: &str, lots: bool) -> Uuid {
    master::save_product(pool, user, master::ProductInput {
        id: None, sku: sku.into(), barcode: None, name: format!("Product {sku}"), description: None, category_id: None,
        uom: None, cost_price: d("10"), selling_price: d("15"), min_stock: d("5"), max_stock: None, default_location_id: None,
        track_lots: lots, track_expiry: lots, status: None }).await.unwrap()
}

fn rline(product: Uuid, loc: Uuid, qty: &str, cost: &str, lot: Option<&str>, expiry: Option<NaiveDate>) -> receipts::ReceiptLine {
    receipts::ReceiptLine { product_id: product, location_id: Some(loc), purchase_order_item_id: None, expected_quantity: None,
        quantity: d(qty), unit_cost: d(cost), lot_number: lot.map(String::from), expiry_date: expiry, notes: None }
}

async fn receive(pool: &PgPool, f: &Fixture, lines: Vec<receipts::ReceiptLine>) -> Uuid {
    let id = receipts::save(pool, &f.user, receipts::ReceiptInput {
        id: None, request_id: None, receipt_date: today(), supplier_id: None, warehouse_id: f.wh, purchase_order_id: None,
        notes: None, items: lines }).await.unwrap();
    receipts::post(pool, &f.user, id).await.unwrap();
    id
}

fn issue_input(f: &Fixture, product: Uuid, qty: &str, loc: Option<Uuid>) -> issues::IssueInput {
    issues::IssueInput { id: None, request_id: None, issue_date: today(), warehouse_id: f.wh, recipient: Some("Bob".into()),
        department: None, customer: None, reference: None, reason: "Sale".into(), notes: None,
        items: vec![issues::IssueLine { product_id: product, location_id: loc, lot_id: None, quantity: d(qty), notes: None }] }
}

async fn on_hand(pool: &PgPool, product: Uuid) -> Decimal {
    sqlx::query_scalar("SELECT COALESCE(sum(quantity),0) FROM inventory_balances WHERE product_id = $1")
        .bind(product).fetch_one(pool).await.unwrap()
}

async fn ledger_count(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM inventory_transactions").fetch_one(pool).await.unwrap()
}

async fn assert_integrity(pool: &PgPool) {
    let r = reports::integrity_check(pool).await.unwrap();
    assert_eq!(r["ok"], json!(true), "integrity check failed: {r}");
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn receipt_posting_updates_balance_ledger_and_is_idempotent(pool: PgPool) {
    let f = fixture(&pool).await;
    let id = receive(&pool, &f, vec![rline(f.product, f.loc_a, "100", "12.5", None, None)]).await;
    assert_eq!(on_hand(&pool, f.product).await, d("100"));
    assert_eq!(ledger_count(&pool).await, 1);
    // posting twice must not double the stock
    receipts::post(&pool, &f.user, id).await.unwrap();
    assert_eq!(on_hand(&pool, f.product).await, d("100"));
    assert_eq!(ledger_count(&pool).await, 1);
    // a posted receipt can no longer be edited or cancelled
    assert!(matches!(receipts::cancel(&pool, &f.user, id).await, Err(AppError::Conflict(_))));
    let doc = receipts::get(&pool, id).await.unwrap();
    assert_eq!(doc["header"]["status"], "POSTED");
    assert!(doc["header"]["receipt_no"].as_str().unwrap().starts_with("GR-"));
    assert_integrity(&pool).await;
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn create_with_same_request_id_returns_same_document(pool: PgPool) {
    let f = fixture(&pool).await;
    let rid = Uuid::new_v4();
    let mk = || receipts::ReceiptInput { id: None, request_id: Some(rid), receipt_date: today(), supplier_id: None, warehouse_id: f.wh,
        purchase_order_id: None, notes: None, items: vec![rline(f.product, f.loc_a, "1", "1", None, None)] };
    let a = receipts::save(&pool, &f.user, mk()).await.unwrap();
    let b = receipts::save(&pool, &f.user, mk()).await.unwrap();
    assert_eq!(a, b);
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM goods_receipts").fetch_one(&pool).await.unwrap();
    assert_eq!(n, 1);
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn issue_rejects_insufficient_stock_and_changes_nothing(pool: PgPool) {
    let f = fixture(&pool).await;
    receive(&pool, &f, vec![rline(f.product, f.loc_a, "10", "10", None, None)]).await;
    let gi = issues::save(&pool, &f.user, issue_input(&f, f.product, "11", None)).await.unwrap();
    let err = issues::post(&pool, &f.user, gi).await.unwrap_err();
    assert!(matches!(err, AppError::InsufficientStock(_)), "{err:?}");
    assert_eq!(on_hand(&pool, f.product).await, d("10"));
    assert_eq!(ledger_count(&pool).await, 1);
    let status: String = sqlx::query_scalar("SELECT status FROM goods_issues WHERE id=$1").bind(gi).fetch_one(&pool).await.unwrap();
    assert_eq!(status, "DRAFT");
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn issue_uses_fefo_then_fifo_and_records_cost(pool: PgPool) {
    let f = fixture(&pool).await;
    let p = new_product(&pool, &f.user, "LOT-1", true).await;
    let t = today();
    receive(&pool, &f, vec![
        rline(p, f.loc_a, "10", "5", Some("LATE"), Some(t + Duration::days(300))),
        rline(p, f.loc_b, "10", "7", Some("EARLY"), Some(t + Duration::days(30))),
    ]).await;
    let gi = issues::save(&pool, &f.user, issue_input(&f, p, "15", None)).await.unwrap();
    issues::post(&pool, &f.user, gi).await.unwrap();
    // EARLY (expires first) fully consumed, 5 from LATE
    let rows: Vec<(String, Decimal)> = sqlx::query_as(
        "SELECT l.lot_number, b.quantity FROM inventory_balances b JOIN inventory_lots l ON l.id = b.lot_id WHERE b.product_id=$1 ORDER BY l.lot_number")
        .bind(p).fetch_all(&pool).await.unwrap();
    assert_eq!(rows, vec![("EARLY".to_string(), d("0")), ("LATE".to_string(), d("5"))]);
    let cost: Decimal = sqlx::query_scalar("SELECT total_cost FROM goods_issue_items WHERE goods_issue_id=$1").bind(gi).fetch_one(&pool).await.unwrap();
    assert_eq!(cost, d("95")); // 10*7 + 5*5
    assert_integrity(&pool).await;
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn lot_tracked_product_requires_lot_and_expiry(pool: PgPool) {
    let f = fixture(&pool).await;
    let p = new_product(&pool, &f.user, "LOT-2", true).await;
    let id = receipts::save(&pool, &f.user, receipts::ReceiptInput { id: None, request_id: None, receipt_date: today(), supplier_id: None,
        warehouse_id: f.wh, purchase_order_id: None, notes: None, items: vec![rline(p, f.loc_a, "1", "1", None, None)] }).await.unwrap();
    assert!(matches!(receipts::post(&pool, &f.user, id).await, Err(AppError::Validation(_))));
    assert_eq!(on_hand(&pool, p).await, d("0"));
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn negative_stock_needs_setting_and_permission(pool: PgPool) {
    let f = fixture(&pool).await;
    receive(&pool, &f, vec![rline(f.product, f.loc_a, "2", "10", None, None)]).await;
    let gi = issues::save(&pool, &f.user, issue_input(&f, f.product, "5", Some(f.loc_a))).await.unwrap();
    assert!(issues::post(&pool, &f.user, gi).await.is_err());
    settings::update(&pool, "inventory", &json!({"allow_negative_stock": true})).await.unwrap();
    // admin has inventory.negative -> allowed now
    issues::post(&pool, &f.user, gi).await.unwrap();
    assert_eq!(on_hand(&pool, f.product).await, d("-3"));
    let neg = reports::integrity_check(&pool).await.unwrap();
    assert_eq!(neg["negative_balances"].as_array().unwrap().len(), 1);
    assert_integrity(&pool).await;
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn transfer_moves_stock_atomically_and_keeps_lot(pool: PgPool) {
    let f = fixture(&pool).await;
    let wh2 = master::save_warehouse(&pool, &f.user, master::WarehouseInput {
        id: None, code: "WH2".into(), name: "Second".into(), address: None, manager: None, phone: None, status: None }).await.unwrap();
    receive(&pool, &f, vec![rline(f.product, f.loc_a, "10", "10", Some("L1"), None)]).await;
    let mk = |qty: &str| transfers::TransferInput { id: None, request_id: None, transfer_date: today(), source_warehouse_id: f.wh,
        destination_warehouse_id: wh2, notes: None,
        items: vec![transfers::TransferLine { product_id: f.product, source_location_id: None, destination_location_id: None, lot_id: None, quantity: d(qty), notes: None }] };
    // too much: nothing moves
    let bad = transfers::save(&pool, &f.user, mk("11")).await.unwrap();
    assert!(transfers::post(&pool, &f.user, bad).await.is_err());
    let good = transfers::save(&pool, &f.user, mk("4")).await.unwrap();
    transfers::post(&pool, &f.user, good).await.unwrap();
    transfers::post(&pool, &f.user, good).await.unwrap(); // idempotent
    let by_wh: Vec<(String, String, Decimal)> = sqlx::query_as(
        "SELECT w.code, l.lot_number, b.quantity FROM inventory_balances b JOIN warehouses w ON w.id=b.warehouse_id
         JOIN inventory_lots l ON l.id=b.lot_id ORDER BY w.code")
        .fetch_all(&pool).await.unwrap();
    assert_eq!(by_wh, vec![("WH1".into(), "L1".into(), d("6")), ("WH2".into(), "L1".into(), d("4"))]);
    assert_eq!(on_hand(&pool, f.product).await, d("10"));
    assert_integrity(&pool).await;
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn transfer_inside_warehouse_requires_source_location(pool: PgPool) {
    let f = fixture(&pool).await;
    let r = transfers::save(&pool, &f.user, transfers::TransferInput { id: None, request_id: None, transfer_date: today(),
        source_warehouse_id: f.wh, destination_warehouse_id: f.wh, notes: None,
        items: vec![transfers::TransferLine { product_id: f.product, source_location_id: None, destination_location_id: Some(f.loc_b), lot_id: None, quantity: d("1"), notes: None }] }).await;
    assert!(matches!(r, Err(AppError::Validation(_))));
}

/// Many concurrent issues against the same stock: exactly as many succeed as stock allows,
/// and the balance never goes below zero.
#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn concurrent_issues_never_oversell(pool: PgPool) {
    let f = fixture(&pool).await;
    receive(&pool, &f, vec![rline(f.product, f.loc_a, "20", "10", None, None)]).await;
    let mut ids = Vec::new();
    for _ in 0..10 {
        ids.push(issues::save(&pool, &f.user, issue_input(&f, f.product, "3", None)).await.unwrap());
    }
    let mut handles = Vec::new();
    for id in ids {
        let pool = pool.clone();
        let user = f.user.clone();
        handles.push(tokio::spawn(async move { issues::post(&pool, &user, id).await }));
    }
    let mut ok = 0;
    for h in handles {
        match h.await.unwrap() {
            Ok(()) => ok += 1,
            Err(AppError::InsufficientStock(_)) => {}
            Err(e) => panic!("unexpected error {e:?}"),
        }
    }
    assert_eq!(ok, 6);
    assert_eq!(on_hand(&pool, f.product).await, d("2"));
    assert_integrity(&pool).await;
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn purchase_order_partial_receiving_and_status(pool: PgPool) {
    let f = fixture(&pool).await;
    let sup = master::save_supplier(&pool, &f.user, master::SupplierInput { id: None, code: "S1".into(), name: "Sup".into(),
        contact_person: None, phone: None, email: None, address: None, tax_id: None, payment_terms: None, notes: None, status: None }).await.unwrap();
    let po = purchasing::save(&pool, &f.user, purchasing::PoInput { id: None, supplier_id: sup, warehouse_id: f.wh, order_date: today(),
        expected_date: None, notes: None,
        items: vec![purchasing::PoLine { product_id: f.product, quantity: d("10"), unit_price: d("3"), notes: None }] }).await.unwrap();
    // cannot receive before approval
    assert!(purchasing::create_receipt(&pool, &f.user, po, today()).await.is_err());
    purchasing::set_status(&pool, &f.user, po, "approve").await.unwrap();

    let gr = purchasing::create_receipt(&pool, &f.user, po, today()).await.unwrap();
    sqlx::query("UPDATE goods_receipt_items SET quantity = 4 WHERE goods_receipt_id = $1").bind(gr).execute(&pool).await.unwrap();
    receipts::post(&pool, &f.user, gr).await.unwrap();
    let st: String = sqlx::query_scalar("SELECT status FROM purchase_orders WHERE id=$1").bind(po).fetch_one(&pool).await.unwrap();
    assert_eq!(st, "PARTIALLY_RECEIVED");

    // second receipt prefilled with the outstanding 6; over-receiving is rejected
    let gr2 = purchasing::create_receipt(&pool, &f.user, po, today()).await.unwrap();
    let q: Decimal = sqlx::query_scalar("SELECT quantity FROM goods_receipt_items WHERE goods_receipt_id=$1").bind(gr2).fetch_one(&pool).await.unwrap();
    assert_eq!(q, d("6"));
    sqlx::query("UPDATE goods_receipt_items SET quantity = 7 WHERE goods_receipt_id = $1").bind(gr2).execute(&pool).await.unwrap();
    assert!(matches!(receipts::post(&pool, &f.user, gr2).await, Err(AppError::Validation(_))));
    sqlx::query("UPDATE goods_receipt_items SET quantity = 6 WHERE goods_receipt_id = $1").bind(gr2).execute(&pool).await.unwrap();
    receipts::post(&pool, &f.user, gr2).await.unwrap();
    let st: String = sqlx::query_scalar("SELECT status FROM purchase_orders WHERE id=$1").bind(po).fetch_one(&pool).await.unwrap();
    assert_eq!(st, "COMPLETED");
    assert_eq!(on_hand(&pool, f.product).await, d("10"));
    assert!(purchasing::set_status(&pool, &f.user, po, "cancel").await.is_err());
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn count_posts_variance_against_current_balance(pool: PgPool) {
    let f = fixture(&pool).await;
    receive(&pool, &f, vec![rline(f.product, f.loc_a, "10", "10", None, None)]).await;
    let other = new_product(&pool, &f.user, "FOUND-1", false).await;
    let cnt = adjustments::count_create(&pool, &f.user, adjustments::CountCreate {
        count_date: today(), warehouse_id: f.wh, location_id: None, category_id: None, notes: None }).await.unwrap();
    let doc = adjustments::count_get(&pool, cnt).await.unwrap();
    let items = doc["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    let line: Uuid = serde_json::from_value(items[0]["id"].clone()).unwrap();
    // 2 units issued while counting; counter finds 7 on the shelf -> variance vs. current 8 is -1
    let gi = issues::save(&pool, &f.user, issue_input(&f, f.product, "2", None)).await.unwrap();
    issues::post(&pool, &f.user, gi).await.unwrap();
    adjustments::count_record(&pool, &f.user, cnt, vec![
        adjustments::CountEntry { id: Some(line), product_id: None, location_id: None, lot_id: None, counted_quantity: Some(d("7")), unit_cost: None, notes: None },
        adjustments::CountEntry { id: None, product_id: Some(other), location_id: Some(f.loc_b), lot_id: None, counted_quantity: Some(d("3")), unit_cost: Some(d("2")), notes: None },
    ]).await.unwrap();
    let adj = adjustments::count_post(&pool, &f.user, cnt).await.unwrap();
    assert!(adj.is_some());
    assert_eq!(on_hand(&pool, f.product).await, d("7"));
    assert_eq!(on_hand(&pool, other).await, d("3"));
    // posting again is a no-op
    assert_eq!(adjustments::count_post(&pool, &f.user, cnt).await.unwrap(), adj);
    assert_eq!(on_hand(&pool, f.product).await, d("7"));
    let kinds: Vec<String> = sqlx::query_scalar("SELECT txn_type FROM inventory_transactions WHERE reference_type='STOCK_ADJUSTMENT' ORDER BY seq")
        .fetch_all(&pool).await.unwrap();
    assert_eq!(kinds, vec!["COUNT", "COUNT"]);
    assert_integrity(&pool).await;
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn adjustment_requires_reason_and_cannot_oversell(pool: PgPool) {
    let f = fixture(&pool).await;
    receive(&pool, &f, vec![rline(f.product, f.loc_a, "5", "10", None, None)]).await;
    let mk = |qty: &str, notes: Option<&str>| adjustments::AdjustmentInput { id: None, request_id: None, adjustment_date: today(),
        warehouse_id: f.wh, reason_code: "DAMAGED".into(), notes: notes.map(String::from),
        items: vec![adjustments::AdjustmentLine { product_id: f.product, location_id: Some(f.loc_a), lot_id: None, quantity_change: d(qty), unit_cost: None, notes: None }] };
    assert!(adjustments::save(&pool, &f.user, mk("-1", None)).await.is_err());
    let too_much = adjustments::save(&pool, &f.user, mk("-6", Some("broken"))).await.unwrap();
    assert!(adjustments::post(&pool, &f.user, too_much).await.is_err());
    let ok = adjustments::save(&pool, &f.user, mk("-2", Some("broken"))).await.unwrap();
    adjustments::post(&pool, &f.user, ok).await.unwrap();
    let found = adjustments::save(&pool, &f.user, mk("4", Some("found behind rack"))).await.unwrap();
    adjustments::post(&pool, &f.user, found).await.unwrap();
    assert_eq!(on_hand(&pool, f.product).await, d("7"));
    assert_integrity(&pool).await;
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn ledger_is_append_only(pool: PgPool) {
    let f = fixture(&pool).await;
    receive(&pool, &f, vec![rline(f.product, f.loc_a, "5", "10", None, None)]).await;
    assert!(sqlx::query("UPDATE inventory_transactions SET quantity = 999").execute(&pool).await.is_err());
    assert!(sqlx::query("DELETE FROM inventory_transactions").execute(&pool).await.is_err());
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn product_with_history_cannot_be_deleted(pool: PgPool) {
    let f = fixture(&pool).await;
    let unused = new_product(&pool, &f.user, "UNUSED", false).await;
    master::delete_product(&pool, &f.user, unused).await.unwrap();
    receive(&pool, &f, vec![rline(f.product, f.loc_a, "5", "10", None, None)]).await;
    assert!(matches!(master::delete_product(&pool, &f.user, f.product).await, Err(AppError::Conflict(_))));
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn login_hashing_and_lockout(pool: PgPool) {
    let a = admin(&pool).await;
    let stored: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id=$1").bind(a.id).fetch_one(&pool).await.unwrap();
    assert!(stored.starts_with("$argon2id$"));
    let login = |pw: &str| auth::LoginRequest { username: "ADMIN".into(), password: pw.into() };
    assert!(auth::login(&pool, &login("Admin1234")).await.is_ok()); // case-insensitive username
    for _ in 0..5 {
        assert!(auth::login(&pool, &login("wrong-pass1")).await.is_err());
    }
    // locked now, even with the right password
    let e = auth::login(&pool, &login("Admin1234")).await.unwrap_err();
    assert!(e.to_string().contains("locked"), "{e}");
    let hist: i64 = sqlx::query_scalar("SELECT count(*) FROM login_history").fetch_one(&pool).await.unwrap();
    assert_eq!(hist, 7);
    // second setup is refused
    assert!(auth::initial_setup(&pool, &SetupRequest { username: "x2x".into(), full_name: "x".into(), password: "Passw0rd1".into(), company_name: None }).await.is_err());
}

async fn ctx_for(pool: &PgPool) -> Ctx {
    let opts = pool.connect_options();
    let url = std::env::var("DATABASE_URL").unwrap();
    let mut cfg = db::DbConfig::from_url(&url).unwrap();
    cfg.database = opts.get_database().unwrap().to_string();
    cfg.pg_bin_dir = std::env::var_os("WMS_PG_BIN_DIR").map(Into::into);
    Ctx::new(pool.clone(), cfg, std::env::temp_dir().join(format!("wms-test-{}", Uuid::new_v4())))
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn rpc_enforces_authentication_and_permissions(pool: PgPool) {
    let ctx = ctx_for(&pool).await;
    let st = dispatch(&ctx, "app.status", json!({})).await.unwrap();
    assert_eq!(st["needs_setup"], true);
    assert!(matches!(dispatch(&ctx, "products.list", json!({})).await, Err(AppError::Unauthorized)));
    dispatch(&ctx, "auth.setup", json!({"username": "admin", "full_name": "A", "password": "Admin1234"})).await.unwrap();
    dispatch(&ctx, "users.save", json!({"username": "viewer", "full_name": "V", "password": "Viewer123", "roles": ["VIEWER"]})).await.unwrap();
    dispatch(&ctx, "auth.logout", json!({})).await.unwrap();
    dispatch(&ctx, "auth.login", json!({"username": "viewer", "password": "Viewer123"})).await.unwrap();
    // new users must change their password first
    assert!(matches!(dispatch(&ctx, "products.list", json!({})).await, Err(AppError::Forbidden(_))));
    dispatch(&ctx, "auth.change_password", json!({"current_password": "Viewer123", "new_password": "Viewer456"})).await.unwrap();
    dispatch(&ctx, "products.list", json!({"page": 1})).await.unwrap();
    let e = dispatch(&ctx, "products.save", json!({"sku": "X", "name": "X"})).await.unwrap_err();
    assert!(matches!(e, AppError::Forbidden(_)));
    assert!(matches!(dispatch(&ctx, "backup.create", json!({})).await, Err(AppError::Forbidden(_))));
    // deactivated users lose access immediately
    dispatch(&ctx, "auth.logout", json!({})).await.unwrap();
    dispatch(&ctx, "auth.login", json!({"username": "admin", "password": "Admin1234"})).await.unwrap();
    let users = dispatch(&ctx, "users.list", json!({"search": "viewer"})).await.unwrap();
    let vid = users["items"][0]["id"].clone();
    dispatch(&ctx, "users.save", json!({"id": vid, "username": "viewer", "full_name": "V", "roles": ["VIEWER"], "is_active": false})).await.unwrap();
    assert!(dispatch(&ctx, "auth.login", json!({"username": "viewer", "password": "Viewer456"})).await.is_err());
    // the last administrator cannot be deactivated
    let me = dispatch(&ctx, "auth.me", json!({})).await.unwrap();
    assert!(dispatch(&ctx, "users.save", json!({"id": me["id"], "username": "admin", "full_name": "A", "roles": ["VIEWER"]})).await.is_err());
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn sample_data_dashboard_and_reports(pool: PgPool) {
    let ctx = ctx_for(&pool).await;
    dispatch(&ctx, "auth.setup", json!({"username": "admin", "full_name": "A", "password": "Admin1234"})).await.unwrap();
    dispatch(&ctx, "system.sample_data", json!({})).await.unwrap();
    assert_integrity(&pool).await;
    let dash = dispatch(&ctx, "dashboard.get", json!({})).await.unwrap();
    assert_eq!(dash["kpi"]["total_products"], 12);
    assert!(dash["kpi"]["total_value"].as_f64().unwrap() > 0.0);
    assert_eq!(dash["movement"].as_array().unwrap().len(), 30);
    assert!(!dash["recent"].as_array().unwrap().is_empty());
    assert!(dash["alerts"].as_array().unwrap().iter().any(|a| a["kind"] == "EXPIRING"));
    for (m, extra) in [
        ("products.list", json!({"stock_status": "LOW"})),
        ("inventory.balances", json!({"group": "lot"})),
        ("inventory.balances", json!({"group": "warehouse"})),
        ("reports.valuation", json!({})),
        ("reports.movements", json!({"txn_type": "ISSUE"})),
        ("reports.documents", json!({"kind": "receipts"})),
        ("reports.documents", json!({"kind": "issues"})),
        ("reports.documents", json!({"kind": "transfers"})),
        ("reports.documents", json!({"kind": "adjustments"})),
        ("reports.alerts", json!({"kind": "low"})),
        ("reports.alerts", json!({"kind": "out"})),
        ("reports.lots", json!({"days": 60})),
        ("receipts.list", json!({})), ("issues.list", json!({})), ("transfers.list", json!({})), ("adjustments.list", json!({})),
        ("po.list", json!({})), ("suppliers.list", json!({})), ("users.list", json!({})), ("audit.list", json!({})), ("logins.list", json!({})),
    ] {
        let r = dispatch(&ctx, m, extra.clone()).await.unwrap_or_else(|e| panic!("{m} {extra}: {e}"));
        assert!(r["items"].is_array(), "{m}");
    }
    let val = dispatch(&ctx, "reports.valuation", json!({"all": true})).await.unwrap();
    let total: f64 = val["items"].as_array().unwrap().iter().map(|r| r["value"].as_f64().unwrap()).sum();
    assert!((total - dash["kpi"]["total_value"].as_f64().unwrap()).abs() < 0.01);
    let page = dispatch(&ctx, "products.list", json!({"page": 2, "page_size": 5, "sort": "name", "dir": "desc"})).await.unwrap();
    assert_eq!(page["total"], 12);
    assert_eq!(page["items"].as_array().unwrap().len(), 5);
    let found = dispatch(&ctx, "products.lookup", json!({"term": "8930000001000"})).await.unwrap();
    assert_eq!(found[0]["sku"], "ELEC-001");
    // second load refused
    assert!(dispatch(&ctx, "system.sample_data", json!({})).await.is_err());
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn product_import_and_export_roundtrip(pool: PgPool) {
    let ctx = ctx_for(&pool).await;
    dispatch(&ctx, "auth.setup", json!({"username": "admin", "full_name": "A", "password": "Admin1234"})).await.unwrap();
    let dir = std::env::temp_dir().join(format!("wms-io-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("products.csv");
    std::fs::write(&csv, "\u{feff}SKU,Name,UOM,Cost Price,Selling Price,Min Stock\nA-1,Cà phê sữa,PCS,\"1,000\",1500,2\nA-2,Trà,BOX,5,7,0\n").unwrap();
    let r = dispatch(&ctx, "products.import", json!({"path": csv, "dry_run": true})).await.unwrap();
    assert_eq!(r["created"], 2);
    assert_eq!(dispatch(&ctx, "products.list", json!({})).await.unwrap()["total"], 0);
    let r = dispatch(&ctx, "products.import", json!({"path": csv})).await.unwrap();
    assert_eq!(r["created"], 2);
    // re-import updates by SKU; a bad row aborts everything
    std::fs::write(&csv, "sku,name,cost_price\nA-1,Cà phê đen,1200\nA-3,,5\n").unwrap();
    let r = dispatch(&ctx, "products.import", json!({"path": csv})).await.unwrap();
    assert_eq!(r["errors"].as_array().unwrap().len(), 1);
    assert_eq!(r["errors"][0]["row"], 3);
    let p = dispatch(&ctx, "products.list", json!({"search": "A-1"})).await.unwrap();
    assert_eq!(p["items"][0]["name"], "Cà phê sữa");
    assert_eq!(p["items"][0]["cost_price"].as_f64().unwrap(), 1000.0);

    let cols = json!([{"key": "sku", "header": "SKU"}, {"key": "name", "header": "Name"}, {"key": "cost_price", "header": "Cost price"}]);
    for f in ["out.csv", "out.xlsx"] {
        let path = dir.join(f);
        let r = dispatch(&ctx, "export.run", json!({"method": "products.list", "params": {}, "columns": cols, "path": path})).await.unwrap();
        assert_eq!(r["rows"], 2);
        assert!(std::fs::metadata(&path).unwrap().len() > 0);
    }
    let exported = std::fs::read_to_string(dir.join("out.csv")).unwrap();
    assert!(exported.contains("Cà phê sữa"));
    // xlsx import of the exported file works too (headers map by name)
    let r = dispatch(&ctx, "products.import", json!({"path": dir.join("out.xlsx"), "dry_run": true})).await.unwrap();
    assert_eq!(r["errors"].as_array().unwrap().len(), 0, "{r}");
    assert_eq!(r["updated"], 2);
    assert!(dispatch(&ctx, "export.run", json!({"method": "auth.logout", "params": {}, "columns": cols, "path": dir.join("x.csv")})).await.is_err());
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn backup_and_restore_roundtrip(pool: PgPool) {
    if which("pg_dump").is_none() && std::env::var_os("WMS_PG_BIN_DIR").is_none() {
        eprintln!("skipping: pg_dump not found (set WMS_PG_BIN_DIR)");
        return;
    }
    let ctx = ctx_for(&pool).await;
    dispatch(&ctx, "auth.setup", json!({"username": "admin", "full_name": "A", "password": "Admin1234"})).await.unwrap();
    dispatch(&ctx, "system.sample_data", json!({})).await.unwrap();
    let before: i64 = ledger_count(&pool).await;
    let file = ctx.backup_dir.join("b1.wmsbak");
    let info = dispatch(&ctx, "backup.create", json!({"path": file})).await.unwrap();
    assert!(info["size_bytes"].as_u64().unwrap() > 1000);
    assert!(dispatch(&ctx, "backup.validate", json!({"path": file})).await.is_ok());
    // garbage is rejected before touching the database
    let junk = ctx.backup_dir.join("junk.wmsbak");
    std::fs::write(&junk, b"not a dump").unwrap();
    assert!(dispatch(&ctx, "backup.restore", json!({"path": junk, "confirm": "RESTORE"})).await.is_err());
    assert!(dispatch(&ctx, "backup.restore", json!({"path": file})).await.is_err()); // needs confirmation

    // change data, then restore
    sqlx::query("UPDATE products SET name = 'CHANGED'").execute(&pool).await.unwrap();
    let r = dispatch(&ctx, "backup.restore", json!({"path": file, "confirm": "RESTORE"})).await.unwrap();
    assert!(r["safety_backup"].as_str().unwrap().contains("pre-restore"));
    let p2 = ctx.pool().await;
    let changed: i64 = sqlx::query_scalar("SELECT count(*) FROM products WHERE name = 'CHANGED'").fetch_one(&p2).await.unwrap();
    assert_eq!(changed, 0);
    let after: i64 = sqlx::query_scalar("SELECT count(*) FROM inventory_transactions").fetch_one(&p2).await.unwrap();
    assert_eq!(after, before);
    assert_integrity(&p2).await;
    let files = dispatch(&ctx, "backup.list", json!({})).await.unwrap();
    assert!(files["files"].as_array().unwrap().len() >= 2);
}

fn which(bin: &str) -> Option<std::path::PathBuf> {
    std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join(bin)).find(|p| p.is_file()))
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn list_params_sanitise_sorting_and_search(pool: PgPool) {
    let f = fixture(&pool).await;
    let _ = f;
    let ctx = ctx_for(&pool).await;
    dispatch(&ctx, "auth.login", json!({"username": "admin", "password": "Admin1234"})).await.unwrap();
    let r = dispatch(&ctx, "products.list", json!({"sort": "name; DROP TABLE products", "search": "%' OR 1=1 --"})).await.unwrap();
    assert_eq!(r["total"], 0);
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM products").fetch_one(&pool).await.unwrap();
    assert_eq!(n, 1);
    let _: Value = dispatch(&ctx, "products.list", json!({"search": "sku-1"})).await.unwrap();
}
