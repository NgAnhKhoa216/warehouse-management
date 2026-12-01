//! Sample data, created through the normal services so every stock movement is in the ledger.

use chrono::{Duration, NaiveDate, Utc};
use rust_decimal::Decimal;
use sqlx::PgPool;
use uuid::Uuid;

use crate::auth::CurrentUser;
use crate::error::{AppError, AppResult};
use crate::{adjustments, issues, master, purchasing, receipts, transfers};

fn d(v: i64) -> Decimal {
    Decimal::from(v)
}

pub async fn load(pool: &PgPool, user: &CurrentUser) -> AppResult<()> {
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM products").fetch_one(pool).await?;
    if n > 0 {
        return Err(AppError::Conflict("Sample data can only be loaded into an empty database".into()));
    }
    let today = Utc::now().date_naive();
    let day = |offset: i64| -> NaiveDate { today - Duration::days(offset) };

    let cats = [("ELEC", "Điện tử / Electronics"), ("FOOD", "Thực phẩm / Food"), ("OFFICE", "Văn phòng phẩm / Office"), ("TOOLS", "Dụng cụ / Tools")];
    let mut cat_ids = Vec::new();
    for (c, name) in cats {
        cat_ids.push(master::save_category(pool, user, master::CategoryInput { id: None, code: c.into(), name: name.into(), parent_id: None }).await?);
    }

    let wh_main = master::save_warehouse(pool, user, master::WarehouseInput {
        id: None, code: "WH-HCM".into(), name: "Kho Hồ Chí Minh".into(), address: Some("12 Nguyễn Văn Linh, Q.7, TP.HCM".into()),
        manager: Some("Nguyễn Văn A".into()), phone: Some("028 3888 0000".into()), status: None }).await?;
    let wh_hn = master::save_warehouse(pool, user, master::WarehouseInput {
        id: None, code: "WH-HN".into(), name: "Kho Hà Nội".into(), address: Some("45 Phạm Hùng, Cầu Giấy, Hà Nội".into()),
        manager: Some("Trần Thị B".into()), phone: None, status: None }).await?;
    let mut locs = Vec::new();
    for zone in ["A", "B"] {
        for rack in 1..=2 {
            let id = master::save_location(pool, user, master::LocationInput {
                id: None, warehouse_id: wh_main, code: format!("{zone}-{rack:02}-01"), name: None, zone: Some(zone.into()),
                rack: Some(format!("{rack:02}")), shelf: Some("01".into()), bin: None, capacity: Some(d(1000)), status: None }).await?;
            locs.push(id);
        }
    }
    let hn_loc = master::save_location(pool, user, master::LocationInput {
        id: None, warehouse_id: wh_hn, code: "A-01-01".into(), name: None, zone: Some("A".into()), rack: Some("01".into()),
        shelf: Some("01".into()), bin: None, capacity: None, status: None }).await?;

    let sup = |code: &str, name: &str, contact: &str| master::SupplierInput {
        id: None, code: code.into(), name: name.into(), contact_person: Some(contact.into()), phone: Some("0900 000 000".into()),
        email: Some(format!("sales@{}.vn", code.to_lowercase())), address: None, tax_id: None, payment_terms: Some("30 ngày".into()),
        notes: None, status: None };
    let s1 = master::save_supplier(pool, user, sup("SUP-ANPHAT", "Công ty TNHH An Phát", "Lê Văn C")).await?;
    let s2 = master::save_supplier(pool, user, sup("SUP-MINHLONG", "Minh Long Trading", "Phạm Thị D")).await?;

    // (sku, name, category idx, uom, cost, price, min, max, lots, expiry)
    let products: [(&str, &str, usize, &str, i64, i64, i64, i64, bool, bool); 12] = [
        ("ELEC-001", "Chuột không dây Logi M190", 0, "PCS", 180_000, 250_000, 20, 200, false, false),
        ("ELEC-002", "Bàn phím cơ K68", 0, "PCS", 650_000, 890_000, 10, 100, false, false),
        ("ELEC-003", "Cáp USB-C 1m", 0, "PCS", 35_000, 60_000, 50, 500, false, false),
        ("ELEC-004", "Tai nghe Bluetooth", 0, "PCS", 420_000, 590_000, 10, 80, false, false),
        ("FOOD-001", "Cà phê hạt Arabica 1kg", 1, "BAG", 210_000, 290_000, 15, 120, true, true),
        ("FOOD-002", "Trà xanh túi lọc (hộp 100)", 1, "BOX", 65_000, 95_000, 20, 200, true, true),
        ("FOOD-003", "Nước suối 500ml (thùng 24)", 1, "CTN", 85_000, 110_000, 30, 300, true, true),
        ("OFF-001", "Giấy A4 Double A 80gsm", 2, "REAM", 72_000, 95_000, 40, 400, false, false),
        ("OFF-002", "Bút bi Thiên Long (hộp 20)", 2, "BOX", 48_000, 70_000, 20, 150, false, false),
        ("OFF-003", "Bìa hồ sơ nhựa", 2, "PCS", 6_000, 12_000, 100, 1000, false, false),
        ("TOOL-001", "Máy khoan Bosch GSB 550", 3, "PCS", 950_000, 1_290_000, 5, 30, false, false),
        ("TOOL-002", "Bộ tua vít 32 món", 3, "SET", 120_000, 185_000, 10, 60, false, false),
    ];
    let mut pids = Vec::new();
    for (i, (sku, name, cat, uom, cost, price, min, max, lots, exp)) in products.iter().enumerate() {
        let id = master::save_product(pool, user, master::ProductInput {
            id: None, sku: sku.to_string(), barcode: Some(format!("893{:010}", 1000 + i)), name: name.to_string(), description: None,
            category_id: Some(cat_ids[*cat]), uom: Some(uom.to_string()), cost_price: d(*cost), selling_price: d(*price),
            min_stock: d(*min), max_stock: Some(d(*max)), default_location_id: Some(locs[i % locs.len()]), track_lots: *lots,
            track_expiry: *exp, status: None }).await?;
        pids.push((id, *cost, *lots));
    }

    // Purchase order -> approved -> receipt from PO (partially received)
    let po = purchasing::save(pool, user, purchasing::PoInput {
        id: None, supplier_id: s1, warehouse_id: wh_main, order_date: day(20), expected_date: Some(day(15)), notes: Some("Đơn hàng mẫu".into()),
        items: pids.iter().take(4).map(|(id, cost, _)| purchasing::PoLine { product_id: *id, quantity: d(100), unit_price: d(*cost), notes: None }).collect(),
    }).await?;
    purchasing::set_status(pool, user, po, "approve").await?;
    let gr = purchasing::create_receipt(pool, user, po, day(15)).await?;
    // receive only 60 of the first line to show partial receiving
    sqlx::query("UPDATE goods_receipt_items SET quantity = 60 WHERE goods_receipt_id = $1 AND line_no = 1").bind(gr).execute(pool).await?;
    receipts::post(pool, user, gr).await?;

    // Direct receipts for the other products, two lots for food items
    let mut items = Vec::new();
    for (i, (id, cost, lots)) in pids.iter().enumerate().skip(4) {
        let qty = d(40 + (i as i64 * 13) % 90);
        if *lots {
            for (k, months) in [(1, 2i64), (2, 9)] {
                items.push(receipts::ReceiptLine {
                    product_id: *id, location_id: Some(locs[i % locs.len()]), purchase_order_item_id: None, expected_quantity: None,
                    quantity: qty, unit_cost: d(*cost), lot_number: Some(format!("L{}-{k}", 2600 + i)),
                    expiry_date: Some(today + Duration::days(30 * months - 45)), notes: None });
            }
        } else {
            items.push(receipts::ReceiptLine {
                product_id: *id, location_id: Some(locs[i % locs.len()]), purchase_order_item_id: None, expected_quantity: None,
                quantity: qty, unit_cost: d(*cost), lot_number: None, expiry_date: None, notes: None });
        }
    }
    let gr2 = receipts::save(pool, user, receipts::ReceiptInput {
        id: None, request_id: Some(Uuid::new_v4()), receipt_date: day(10), supplier_id: Some(s2), warehouse_id: wh_main,
        purchase_order_id: None, notes: Some("Nhập kho mẫu".into()), items }).await?;
    receipts::post(pool, user, gr2).await?;

    // Issues spread over the last days
    for (k, offset) in [9i64, 7, 5, 3, 1, 0].iter().enumerate() {
        let lines: Vec<issues::IssueLine> = pids.iter().enumerate()
            .filter(|(i, _)| (i + k) % 3 == 0)
            .map(|(i, (id, _, _))| issues::IssueLine { product_id: *id, location_id: None, lot_id: None, quantity: d(3 + ((i + k) as i64 % 7)), notes: None })
            .collect();
        let gi = issues::save(pool, user, issues::IssueInput {
            id: None, request_id: None, issue_date: day(*offset), warehouse_id: wh_main, recipient: Some("Phòng Kinh doanh".into()),
            department: Some("Sales".into()), customer: Some(format!("Khách hàng {}", k + 1)), reference: Some(format!("SO-{:04}", 100 + k)),
            reason: "Xuất bán".into(), notes: None, items: lines }).await?;
        issues::post(pool, user, gi).await?;
    }

    // Transfer to Hanoi
    let tr = transfers::save(pool, user, transfers::TransferInput {
        id: None, request_id: None, transfer_date: day(2), source_warehouse_id: wh_main, destination_warehouse_id: wh_hn, notes: Some("Bổ sung hàng cho kho HN".into()),
        items: vec![
            transfers::TransferLine { product_id: pids[0].0, source_location_id: None, destination_location_id: Some(hn_loc), lot_id: None, quantity: d(15), notes: None },
            transfers::TransferLine { product_id: pids[7].0, source_location_id: None, destination_location_id: Some(hn_loc), lot_id: None, quantity: d(20), notes: None },
        ] }).await?;
    transfers::post(pool, user, tr).await?;

    // A damage adjustment
    let adj = adjustments::save(pool, user, adjustments::AdjustmentInput {
        id: None, request_id: None, adjustment_date: day(1), warehouse_id: wh_main, reason_code: "DAMAGED".into(),
        notes: Some("Hàng bể vỡ khi vận chuyển".into()),
        items: vec![adjustments::AdjustmentLine { product_id: pids[2].0, location_id: Some(locs[2]), lot_id: None, quantity_change: d(-2), unit_cost: None, notes: None }],
    }).await?;
    adjustments::post(pool, user, adj).await?;

    // A draft receipt and a pending PO for the to-do lists
    purchasing::save(pool, user, purchasing::PoInput {
        id: None, supplier_id: s2, warehouse_id: wh_hn, order_date: day(0), expected_date: Some(today + Duration::days(7)), notes: None,
        items: vec![purchasing::PoLine { product_id: pids[10].0, quantity: d(10), unit_price: d(950_000), notes: None }] }).await?;
    Ok(())
}
