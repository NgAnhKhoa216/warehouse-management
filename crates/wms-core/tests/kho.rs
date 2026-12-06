//! Integration tests against a real PostgreSQL server, through the same RPC entry point the
//! desktop app uses. Each test gets a fresh database (sqlx::test) with all migrations applied,
//! including the v0.1 → v0.2 migration. Requires DATABASE_URL pointing at a role with CREATEDB.

use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;
use wms_core::auth::{self, SetupRequest};
use wms_core::error::AppError;
use wms_core::*;

async fn ctx_for(pool: &PgPool) -> Ctx {
    let opts = pool.connect_options();
    let url = std::env::var("DATABASE_URL").unwrap();
    let mut cfg = db::DbConfig::from_url(&url).unwrap();
    cfg.database = opts.get_database().unwrap().to_string();
    cfg.pg_bin_dir = std::env::var_os("WMS_PG_BIN_DIR").map(Into::into);
    Ctx::new(pool.clone(), cfg, std::env::temp_dir().join(format!("wms-test-{}", Uuid::new_v4())))
}

async fn rpc(ctx: &Ctx, method: &str, params: Value) -> Value {
    match dispatch(ctx, method, params.clone()).await {
        Ok(v) => v,
        Err(e) => panic!("{method} {params} failed: {e}"),
    }
}

async fn rpc_err(ctx: &Ctx, method: &str, params: Value) -> AppError {
    dispatch(ctx, method, params).await.expect_err(method)
}

async fn login(ctx: &Ctx, username: &str, password: &str) {
    let _ = dispatch(ctx, "auth.logout", json!({})).await;
    rpc(ctx, "auth.login", json!({"username": username, "password": password})).await;
}

struct Shop {
    kho: i64,
    khu_a: i64,
    khu_b: i64,
    nuoc: i64,
    banh: i64,
    nv1: i64,
    nv2: i64,
}

/// Admin + catalog + two employee accounts (passwords already changed), 100 of each product in kho tổng.
async fn shop(ctx: &Ctx) -> Shop {
    rpc(ctx, "auth.setup", json!({"username": "admin", "full_name": "Admin", "password": "Admin1234"})).await;
    let locs = rpc(ctx, "danhmuc.locations", json!({})).await;
    let kho = locs[0]["id"].as_i64().unwrap();
    assert_eq!(locs[0]["loai"], "KHO_TONG");
    let khu_a = rpc(ctx, "danhmuc.save_location", json!({"ten": "Khu A"})).await["id"].as_i64().unwrap();
    let khu_b = rpc(ctx, "danhmuc.save_location", json!({"ten": "Khu B"})).await["id"].as_i64().unwrap();
    let nuoc = rpc(ctx, "danhmuc.save_product", json!({"ma_hang": "ns1", "ten_hang": "Nước suối", "don_vi_tinh": "chai"})).await["id"].as_i64().unwrap();
    let banh = rpc(ctx, "danhmuc.save_product", json!({"ma_hang": "BK1", "ten_hang": "Bánh", "don_vi_tinh": "cái"})).await["id"].as_i64().unwrap();
    let nv1 = rpc(ctx, "danhmuc.save_employee", json!({"ma_nv": "NV1", "ten": "An", "username": "nvan", "password": "Tam12345", "role": "NHAN_VIEN"})).await["id"].as_i64().unwrap();
    let nv2 = rpc(ctx, "danhmuc.save_employee", json!({"ma_nv": "NV2", "ten": "Bình", "username": "binh", "password": "Tam12345", "role": "NHAN_VIEN"})).await["id"].as_i64().unwrap();
    rpc(ctx, "kho.post", json!({"loai_phieu": "NHAP_KHO_TONG", "den_vi_tri": kho, "items": [{"product_id": nuoc, "so_luong": 100}, {"product_id": banh, "so_luong": "100"}]})).await;
    for u in ["nvan", "binh"] {
        login(ctx, u, "Tam12345").await;
        rpc(ctx, "auth.change_password", json!({"current_password": "Tam12345", "new_password": "Moi12345"})).await;
    }
    login(ctx, "admin", "Admin1234").await;
    Shop { kho, khu_a, khu_b, nuoc, banh, nv1, nv2 }
}

async fn bal(pool: &PgPool, product: i64, loc: i64) -> f64 {
    let v: Option<f64> = sqlx::query_scalar("SELECT so_luong::float8 FROM stock_balances WHERE product_id=$1 AND location_id=$2")
        .bind(product)
        .bind(loc)
        .fetch_optional(pool)
        .await
        .unwrap();
    v.unwrap_or(0.0)
}

async fn assert_integrity(ctx: &Ctx) {
    let r = rpc(ctx, "baocao.toan_ven", json!({})).await;
    assert_eq!(r["ok"], true, "{r}");
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn posting_moves_stock_and_checks_rules(pool: PgPool) {
    let ctx = ctx_for(&pool).await;
    let s = shop(&ctx).await;
    assert_eq!(bal(&pool, s.nuoc, s.kho).await, 100.0);

    // xuất sang khu cannot exceed kho tổng stock, nothing changes on failure
    let e = rpc_err(&ctx, "kho.post", json!({"loai_phieu": "XUAT_KHO_TONG_SANG_KHU", "tu_vi_tri": s.kho, "den_vi_tri": s.khu_a,
        "items": [{"product_id": s.nuoc, "so_luong": 101}, {"product_id": s.banh, "so_luong": 1}]})).await;
    assert!(matches!(e, AppError::InsufficientStock(_)), "{e}");
    assert!(e.to_string().contains("còn 100, cần 101"), "{e}");
    assert_eq!(bal(&pool, s.banh, s.kho).await, 100.0);

    // duplicate lines are merged; the number has the type prefix and the date
    let r = rpc(&ctx, "kho.post", json!({"loai_phieu": "XUAT_KHO_TONG_SANG_KHU", "tu_vi_tri": s.kho, "den_vi_tri": s.khu_a,
        "items": [{"product_id": s.nuoc, "so_luong": 10}, {"product_id": s.nuoc, "so_luong": 2.5}]})).await;
    assert!(r["so_phieu"].as_str().unwrap().starts_with("PX-"), "{r}");
    assert_eq!(bal(&pool, s.nuoc, s.khu_a).await, 12.5);
    assert_eq!(bal(&pool, s.nuoc, s.kho).await, 87.5);

    // selling more than recorded is allowed (fixed at shift close), returning is not
    rpc(&ctx, "kho.post", json!({"loai_phieu": "BAN_RA", "tu_vi_tri": s.khu_a, "items": [{"product_id": s.nuoc, "so_luong": 15}]})).await;
    assert_eq!(bal(&pool, s.nuoc, s.khu_a).await, -2.5);
    let e = rpc_err(&ctx, "kho.post", json!({"loai_phieu": "TRA_VE_KHO_TONG", "tu_vi_tri": s.khu_a, "den_vi_tri": s.kho, "items": [{"product_id": s.nuoc, "so_luong": 1}]})).await;
    assert!(matches!(e, AppError::InsufficientStock(_)));

    // location / type rules
    let bad = [
        json!({"loai_phieu": "NHAP_KHO_TONG", "den_vi_tri": s.khu_a, "items": [{"product_id": s.nuoc, "so_luong": 1}]}),
        json!({"loai_phieu": "LUAN_CHUYEN", "tu_vi_tri": s.khu_a, "den_vi_tri": s.khu_a, "items": [{"product_id": s.nuoc, "so_luong": 1}]}),
        json!({"loai_phieu": "DIEU_CHINH", "den_vi_tri": s.khu_a, "items": [{"product_id": s.nuoc, "so_luong": 1}]}),
        json!({"loai_phieu": "THAT_THOAT", "tu_vi_tri": s.kho, "items": [{"product_id": s.nuoc, "so_luong": 1}]}),
        json!({"loai_phieu": "BAN_RA", "tu_vi_tri": s.kho, "items": []}),
        json!({"loai_phieu": "BAN_RA", "tu_vi_tri": s.kho, "items": [{"product_id": s.nuoc, "so_luong": 0}]}),
        json!({"loai_phieu": "BAN_RA", "tu_vi_tri": s.kho, "items": [{"product_id": s.nuoc, "so_luong": "abc"}]}),
        json!({"loai_phieu": "XYZ", "tu_vi_tri": s.kho, "items": [{"product_id": s.nuoc, "so_luong": 1}]}),
    ];
    for b in bad {
        assert!(matches!(rpc_err(&ctx, "kho.post", b.clone()).await, AppError::Validation(_)), "{b}");
    }

    // same request id = same voucher (double click / retry)
    let rid = Uuid::new_v4();
    let a = rpc(&ctx, "kho.post", json!({"loai_phieu": "BAN_RA", "tu_vi_tri": s.kho, "request_id": rid, "items": [{"product_id": s.banh, "so_luong": 1}]})).await;
    let b = rpc(&ctx, "kho.post", json!({"loai_phieu": "BAN_RA", "tu_vi_tri": s.kho, "request_id": rid, "items": [{"product_id": s.banh, "so_luong": 1}]})).await;
    assert_eq!(a["so_phieu"], b["so_phieu"]);
    assert_eq!(bal(&pool, s.banh, s.kho).await, 99.0);

    // vouchers can never be edited
    assert!(sqlx::query("UPDATE voucher_lines SET so_luong = 1").execute(&pool).await.is_err());
    assert!(sqlx::query("DELETE FROM vouchers").execute(&pool).await.is_err());
    assert_integrity(&ctx).await;
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn area_staff_are_limited_to_their_own_area(pool: PgPool) {
    let ctx = ctx_for(&pool).await;
    let s = shop(&ctx).await;
    login(&ctx, "nvan", "Moi12345").await;
    let sale = |loc: i64| json!({"loai_phieu": "BAN_RA", "tu_vi_tri": loc, "items": [{"product_id": s.nuoc, "so_luong": 1}]});

    // nothing until a manager assigns an area; no shift is needed
    let e = rpc_err(&ctx, "kho.post", sale(s.khu_a)).await;
    assert!(e.to_string().contains("chưa được phân khu"), "{e}");
    login(&ctx, "admin", "Admin1234").await;
    rpc(&ctx, "khu.nhan_vien", json!({"khu_id": s.khu_a, "employee_ids": [s.nv1]})).await;
    login(&ctx, "nvan", "Moi12345").await;
    let r = rpc(&ctx, "kho.post", json!({"loai_phieu": "XUAT_KHO_TONG_SANG_KHU", "tu_vi_tri": s.kho, "den_vi_tri": s.khu_a, "items": [{"product_id": s.nuoc, "so_luong": 20}]})).await;
    assert!(r["so_phieu"].as_str().unwrap().starts_with("PX-"));

    rpc(&ctx, "kho.post", sale(s.khu_a)).await;
    // other areas, other types and admin screens are refused
    assert!(matches!(rpc_err(&ctx, "kho.post", sale(s.khu_b)).await, AppError::Forbidden(_)));
    assert!(matches!(rpc_err(&ctx, "kho.post", sale(s.kho)).await, AppError::Forbidden(_)));
    for (m, p) in [
        ("kho.post", json!({"loai_phieu": "NHAP_KHO_TONG", "den_vi_tri": s.kho, "items": [{"product_id": s.nuoc, "so_luong": 1}]})),
        ("kho.post", json!({"loai_phieu": "DIEU_CHINH", "den_vi_tri": s.khu_a, "ghi_chu": "x", "items": [{"product_id": s.nuoc, "so_luong": 1}]})),
        ("danhmuc.save_product", json!({"ma_hang": "X", "ten_hang": "X"})),
        ("baocao.ngay", json!({})),
        ("denhang.list", json!({})),
        ("kiemke.ghi", json!({"location_id": s.khu_a, "items": [{"product_id": s.nuoc, "so_luong_thuc_te": 1}]})),
        ("backup.create", json!({})),
        ("ca.mo", json!({})),
        ("ca.ket", json!({"shift_id": 1})),
        ("kiemke.tra_kho", json!({"khu_id": s.khu_a})),
        ("quyen.save", json!({"role": "NHAN_VIEN", "permissions": []})),
        ("danhmuc.delete", json!({"kind": "product", "id": s.nuoc})),
        ("khu.nhan_vien", json!({"khu_id": s.khu_b, "employee_ids": [s.nv1]})),
    ] {
        assert!(matches!(rpc_err(&ctx, m, p.clone()).await, AppError::Forbidden(_)), "{m} {p}");
    }
    // the employee cannot book a sale to somebody else
    rpc(&ctx, "kho.post", json!({"loai_phieu": "BAN_RA", "tu_vi_tri": s.khu_a, "employee_id": s.nv2, "items": [{"product_id": s.nuoc, "so_luong": 1}]})).await;
    let who: Vec<i64> = sqlx::query_scalar("SELECT DISTINCT employee_id FROM vouchers WHERE loai_phieu = 'BAN_RA'").fetch_all(&pool).await.unwrap();
    assert_eq!(who, vec![s.nv1]);

    login(&ctx, "binh", "Moi12345").await;
    // history only shows their own vouchers
    assert_eq!(rpc(&ctx, "lichsu.list", json!({})).await.as_array().unwrap().len(), 0);
    login(&ctx, "nvan", "Moi12345").await;
    assert_eq!(rpc(&ctx, "lichsu.list", json!({})).await.as_array().unwrap().len(), 3);
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn end_of_day_count_returns_everything_and_the_shift_closes(pool: PgPool) {
    let ctx = ctx_for(&pool).await;
    let s = shop(&ctx).await;
    rpc(&ctx, "khu.nhan_vien", json!({"khu_id": s.khu_a, "employee_ids": [s.nv1]})).await;
    // the warehouse opens its working shift by hand, once
    assert!(rpc(&ctx, "ca.current", json!({})).await.is_null());
    let shift_id = rpc(&ctx, "ca.mo", json!({})).await["id"].as_i64().unwrap();
    let e = rpc_err(&ctx, "ca.mo", json!({})).await;
    assert!(e.to_string().contains("đã được mở"), "{e}");
    login(&ctx, "nvan", "Moi12345").await;
    rpc(&ctx, "kho.post", json!({"loai_phieu": "XUAT_KHO_TONG_SANG_KHU", "tu_vi_tri": s.kho, "den_vi_tri": s.khu_a, "items": [{"product_id": s.nuoc, "so_luong": 20}, {"product_id": s.banh, "so_luong": 5}]})).await;
    assert_eq!(rpc(&ctx, "ca.current", json!({})).await["nguoi_mo"], "Admin");
    // sold 8 water, but 7 bánh (2 more than received → -2)
    rpc(&ctx, "kho.post", json!({"loai_phieu": "BAN_RA", "tu_vi_tri": s.khu_a, "items": [{"product_id": s.nuoc, "so_luong": 8}, {"product_id": s.banh, "so_luong": 7}]})).await;
    assert_eq!(bal(&pool, s.banh, s.khu_a).await, -2.0);

    // the warehouse takes the goods back: counted 10 water (2 missing); bánh not counted → treated as 0, the -2 is compensated
    login(&ctx, "admin", "Admin1234").await;
    let r = rpc(&ctx, "kiemke.tra_kho", json!({"khu_id": s.khu_a, "counts": [{"product_id": s.nuoc, "so_luong_thuc_te": 10}]})).await;
    let types: Vec<&str> = r["vouchers"].as_array().unwrap().iter().map(|v| v["loai_phieu"].as_str().unwrap()).collect();
    assert_eq!(types, vec!["THAT_THOAT", "DIEU_CHINH", "TRA_VE_KHO_TONG"], "{r}");
    let water = r["reconciled"].as_array().unwrap().iter().find(|x| x["product_id"] == s.nuoc).unwrap().clone();
    assert_eq!(water["that_thoat"], 2.0);

    // the area is empty, the counted goods are back in kho tổng
    assert_eq!(bal(&pool, s.nuoc, s.khu_a).await, 0.0);
    assert_eq!(bal(&pool, s.banh, s.khu_a).await, 0.0);
    assert_eq!(bal(&pool, s.nuoc, s.kho).await, 90.0);
    assert_eq!(bal(&pool, s.banh, s.kho).await, 95.0);

    // every voucher of the day belongs to the shift; once closed it is locked
    let outside: i64 = sqlx::query_scalar("SELECT count(*) FROM vouchers WHERE shift_id IS DISTINCT FROM $1 AND loai_phieu <> 'NHAP_KHO_TONG'").bind(shift_id).fetch_one(&pool).await.unwrap();
    assert_eq!(outside, 0);
    rpc(&ctx, "ca.ket", json!({"shift_id": shift_id})).await;
    assert!(matches!(rpc_err(&ctx, "ca.ket", json!({"shift_id": shift_id})).await, AppError::Conflict(_)));
    assert!(rpc(&ctx, "ca.current", json!({})).await.is_null());
    let closed = rpc(&ctx, "ca.list", json!({})).await;
    assert_eq!(closed[0]["nguoi_ket"], "Admin");
    let e = rpc_err(&ctx, "kho.post", json!({"loai_phieu": "BAN_RA", "tu_vi_tri": s.khu_a, "shift_id": shift_id, "items": [{"product_id": s.nuoc, "so_luong": 1}]})).await;
    assert!(e.to_string().contains("Ca đã chốt"), "{e}");

    // the loss is owed by the area (khu đền hàng) until paid; the list names who worked there that day
    let open = rpc(&ctx, "denhang.list", json!({})).await;
    let items = open.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["location_id"].as_i64(), Some(s.khu_a));
    assert!(items[0]["employee_id"].is_null());
    assert_eq!(items[0]["nhan_vien_ca"], "An");
    assert_eq!(items[0]["so_luong"], 2.0);
    let id = items[0]["id"].clone();
    rpc(&ctx, "denhang.update", json!({"id": id, "so_tien": 10000})).await;
    rpc(&ctx, "denhang.update", json!({"id": id, "da_dong": true})).await;
    assert!(rpc(&ctx, "denhang.list", json!({})).await.as_array().unwrap().is_empty());
    let paid = rpc(&ctx, "denhang.list", json!({"da_dong": true})).await;
    assert_eq!(paid[0]["so_tien"], 10000.0);
    assert!(!paid[0]["dong_luc"].is_null());
    rpc(&ctx, "denhang.update", json!({"id": id, "so_tien": null})).await;
    assert!(rpc(&ctx, "denhang.list", json!({"da_dong": true})).await[0]["so_tien"].is_null());
    rpc(&ctx, "denhang.add", json!({"employee_id": s.nv2, "noi_dung": "làm vỡ 2 ly"})).await;
    assert!(matches!(rpc_err(&ctx, "denhang.add", json!({"employee_id": s.nv2, "noi_dung": " "})).await, AppError::Validation(_)));

    // reports
    let loss = rpc(&ctx, "baocao.that_thoat", json!({})).await;
    assert_eq!(loss.as_array().unwrap().len(), 1, "{loss}");
    let rec = rpc(&ctx, "baocao.doi_chieu", json!({"location_id": s.khu_a})).await;
    let w = rec.as_array().unwrap().iter().find(|x| x["product_id"] == s.nuoc).unwrap();
    assert_eq!((w["nhap"].as_f64(), w["ban"].as_f64(), w["that_thoat"].as_f64(), w["tra"].as_f64(), w["ton_ly_thuyet"].as_f64()),
               (Some(20.0), Some(8.0), Some(2.0), Some(10.0), Some(0.0)));
    assert_eq!(w["kiem_ke"]["thuc_te"], 10.0);
    let daily = rpc(&ctx, "baocao.ngay", json!({"location_id": s.khu_a})).await;
    assert!(daily.as_array().unwrap().iter().any(|x| x["loai_phieu"] == "BAN_RA" && x["so_luong"] == 8.0));
    assert_integrity(&ctx).await;
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn stock_count_books_shortage_and_surplus(pool: PgPool) {
    let ctx = ctx_for(&pool).await;
    let s = shop(&ctx).await;
    // the kho tổng count needs a responsible employee
    let e = rpc_err(&ctx, "kiemke.ghi", json!({"location_id": s.kho, "items": [{"product_id": s.nuoc, "so_luong_thuc_te": 97}]})).await;
    assert!(matches!(e, AppError::Validation(_)));
    let r = rpc(&ctx, "kiemke.ghi", json!({"location_id": s.kho, "employee_id": s.nv2,
        "items": [{"product_id": s.nuoc, "so_luong_thuc_te": 97}, {"product_id": s.banh, "so_luong_thuc_te": 101}]})).await;
    assert_eq!(r["vouchers"].as_array().unwrap().len(), 2);
    assert_eq!(bal(&pool, s.nuoc, s.kho).await, 97.0);
    assert_eq!(bal(&pool, s.banh, s.kho).await, 101.0);
    let counts: i64 = sqlx::query_scalar("SELECT count(*) FROM stock_counts WHERE so_phieu IS NOT NULL").fetch_one(&pool).await.unwrap();
    assert_eq!(counts, 2);
    let owed: Vec<i64> = sqlx::query_scalar("SELECT employee_id FROM compensations").fetch_all(&pool).await.unwrap();
    assert_eq!(owed, vec![s.nv2]);
    assert!(matches!(rpc_err(&ctx, "kiemke.ghi", json!({"location_id": s.kho, "employee_id": s.nv2, "items": [{"product_id": s.nuoc, "so_luong_thuc_te": -1}]})).await, AppError::Validation(_)));
    assert_integrity(&ctx).await;
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn concurrent_vouchers_never_oversell(pool: PgPool) {
    let ctx = ctx_for(&pool).await;
    let s = shop(&ctx).await;
    let admin = auth::login(&pool, &auth::LoginRequest { username: "admin".into(), password: "Admin1234".into() }).await.unwrap();
    let mut tasks = Vec::new();
    for _ in 0..12 {
        let (pool, admin) = (pool.clone(), admin.clone());
        let v = json!({"loai_phieu": "XUAT_KHO_TONG_SANG_KHU", "tu_vi_tri": s.kho, "den_vi_tri": s.khu_b,
                       "items": [{"product_id": s.nuoc, "so_luong": 9}, {"product_id": s.banh, "so_luong": 1}]});
        tasks.push(tokio::spawn(async move { kho::post(&pool, &admin, serde_json::from_value(v).unwrap()).await }));
    }
    let mut ok = 0;
    for t in tasks {
        if t.await.unwrap().is_ok() {
            ok += 1;
        }
    }
    assert_eq!(ok, 11); // 11 × 9 = 99 ≤ 100
    assert_eq!(bal(&pool, s.nuoc, s.kho).await, 1.0);
    assert_eq!(bal(&pool, s.nuoc, s.khu_b).await, 99.0);
    assert_integrity(&ctx).await;
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn accounts_roles_and_login_security(pool: PgPool) {
    let ctx = ctx_for(&pool).await;
    assert_eq!(rpc(&ctx, "app.status", json!({})).await["needs_setup"], true);
    assert!(matches!(rpc_err(&ctx, "danhmuc.products", json!({})).await, AppError::Unauthorized));
    let s = shop(&ctx).await;
    let stored: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE username = 'nvan'").fetch_one(&pool).await.unwrap();
    assert!(stored.starts_with("$argon2id$"));

    // new accounts must change the password first
    rpc(&ctx, "danhmuc.save_employee", json!({"ma_nv": "TK1", "ten": "Thủ Kho", "username": "thukho", "password": "Tam12345", "role": "THU_KHO"})).await;
    login(&ctx, "thukho", "Tam12345").await;
    assert!(matches!(rpc_err(&ctx, "danhmuc.products", json!({})).await, AppError::Forbidden(_)));
    rpc(&ctx, "auth.change_password", json!({"current_password": "Tam12345", "new_password": "Moi12345"})).await;
    let me = rpc(&ctx, "auth.me", json!({})).await;
    assert_eq!(me["role"], "THU_KHO");
    // thủ kho: nhập kho yes, điều chỉnh / thất thoát / danh mục no
    rpc(&ctx, "kho.post", json!({"loai_phieu": "NHAP_KHO_TONG", "den_vi_tri": s.kho, "items": [{"product_id": s.nuoc, "so_luong": 1}]})).await;
    assert!(matches!(rpc_err(&ctx, "kho.post", json!({"loai_phieu": "THAT_THOAT", "tu_vi_tri": s.kho, "employee_id": s.nv1, "items": [{"product_id": s.nuoc, "so_luong": 1}]})).await, AppError::Forbidden(_)));
    assert!(matches!(rpc_err(&ctx, "baocao.that_thoat", json!({})).await, AppError::Forbidden(_)));
    assert!(matches!(rpc_err(&ctx, "danhmuc.save_location", json!({"ten": "X"})).await, AppError::Forbidden(_)));

    // deactivating the employee blocks the login immediately
    login(&ctx, "admin", "Admin1234").await;
    rpc(&ctx, "danhmuc.save_employee", json!({"id": s.nv2, "ten": "Bình", "dang_hoat_dong": false})).await;
    assert!(dispatch(&ctx, "auth.login", json!({"username": "binh", "password": "Moi12345"})).await.is_err());
    // admin resets a password → must change again
    rpc(&ctx, "danhmuc.save_employee", json!({"id": s.nv1, "ten": "An", "password": "Reset123"})).await;
    login(&ctx, "nvan", "Reset123").await;
    assert_eq!(rpc(&ctx, "auth.me", json!({})).await["must_change_password"], true);

    // duplicates and the last administrator
    login(&ctx, "admin", "Admin1234").await;
    assert!(matches!(rpc_err(&ctx, "danhmuc.save_product", json!({"ma_hang": "NS1", "ten_hang": "x"})).await, AppError::Conflict(_)));
    assert!(matches!(rpc_err(&ctx, "danhmuc.save_employee", json!({"ma_nv": "nv1", "ten": "x"})).await, AppError::Conflict(_)));
    let boss = rpc(&ctx, "danhmuc.save_employee", json!({"ma_nv": "AD1", "ten": "Boss", "username": "boss", "password": "Boss1234", "role": "ADMIN"})).await["id"].clone();
    rpc(&ctx, "danhmuc.save_employee", json!({"id": boss, "ten": "Boss", "role": "QUAN_LY"})).await; // admin (setup user) remains
    assert!(rpc_err(&ctx, "danhmuc.save_employee", json!({"ma_nv": "Y", "ten": "Y", "username": "y1", "password": "short"})).await.to_string().contains("8"));

    // lockout after 5 failures
    for _ in 0..5 {
        assert!(dispatch(&ctx, "auth.login", json!({"username": "ADMIN", "password": "wrong-pass1"})).await.is_err());
    }
    let e = rpc_err(&ctx, "auth.login", json!({"username": "admin", "password": "Admin1234"})).await;
    assert!(e.to_string().contains("locked"), "{e}");
    assert!(auth::initial_setup(&pool, &SetupRequest { username: "x2x".into(), full_name: "x".into(), password: "Passw0rd1".into(), company_name: None }).await.is_err());
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn sample_data_matches_the_demo(pool: PgPool) {
    let ctx = ctx_for(&pool).await;
    rpc(&ctx, "auth.setup", json!({"username": "admin", "full_name": "A", "password": "Admin1234"})).await;
    let r = rpc(&ctx, "system.sample_data", json!({})).await;
    assert!(matches!(rpc_err(&ctx, "system.sample_data", json!({})).await, AppError::Conflict(_)));
    let stock = rpc(&ctx, "kho.stock", json!({})).await;
    let find = |loc: &str, sp: &str| stock.as_array().unwrap().iter().find(|x| x["location_ten"] == loc && x["ten_hang"] == sp).map(|x| x["so_luong_ton"].as_f64().unwrap());
    // same numbers as the demo's "Tồn hiện tại"
    assert_eq!(find("Kho tổng (Sảnh)", "Nước suối Aquafina 500ml"), Some(168.0));
    assert_eq!(find("Kho tổng (Sảnh)", "Bánh mì que"), Some(175.0));
    assert_eq!(find("Lầu 1 - Khu B", "Pepsi lon 330ml"), Some(22.0));
    assert_eq!(find("Lầu 1 - Khu A", "Coca-Cola lon 330ml"), None);
    // yesterday's shift lost 2 Aquafina and 3 bánh mì que (counted 16 of 18, 5 of 8)
    let owed = rpc(&ctx, "denhang.list", json!({})).await;
    assert_eq!(owed.as_array().unwrap().len(), 2);
    // today's warehouse shift is open; sample accounts must change the password
    assert_eq!(rpc(&ctx, "ca.current", json!({})).await["ngay"].as_str(), Some(wms_core::kho::today().to_string().as_str()));
    assert_eq!(rpc(&ctx, "ca.list", json!({})).await.as_array().unwrap().len(), 2);
    login(&ctx, "nv02", r["password"].as_str().unwrap()).await;
    rpc(&ctx, "auth.change_password", json!({"current_password": r["password"], "new_password": "Binh1234"})).await;
    login(&ctx, "admin", "Admin1234").await;
    for (m, p) in [("baocao.ngay", json!({"from": "2000-01-01", "to": "2100-01-01"})), ("baocao.that_thoat", json!({"from": "2000-01-01", "to": "2100-01-01"})),
                   ("baocao.doi_chieu", json!({"location_id": 2, "from": "2000-01-01", "to": "2100-01-01"})), ("lichsu.list", json!({})),
                   ("danhmuc.employees", json!({})), ("audit.list", json!({})), ("logins.list", json!({}))] {
        rpc(&ctx, m, p).await;
    }
    assert_integrity(&ctx).await;
}

fn which(bin: &str) -> Option<std::path::PathBuf> {
    std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join(bin)).find(|p| p.is_file()))
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn backup_and_restore_roundtrip(pool: PgPool) {
    if which("pg_dump").is_none() && std::env::var_os("WMS_PG_BIN_DIR").is_none() {
        eprintln!("skipping: pg_dump not found (set WMS_PG_BIN_DIR)");
        return;
    }
    let ctx = ctx_for(&pool).await;
    rpc(&ctx, "auth.setup", json!({"username": "admin", "full_name": "A", "password": "Admin1234"})).await;
    rpc(&ctx, "system.sample_data", json!({})).await;
    let count = |p: PgPool| async move { sqlx::query_scalar::<_, i64>("SELECT count(*) FROM voucher_lines").fetch_one(&p).await.unwrap() };
    let before = count(pool.clone()).await;
    let file = ctx.backup_dir.join("b1.wmsbak");
    let info = rpc(&ctx, "backup.create", json!({"path": file})).await;
    assert!(info["size_bytes"].as_u64().unwrap() > 1000);
    rpc(&ctx, "backup.validate", json!({"path": file})).await;
    let junk = ctx.backup_dir.join("junk.wmsbak");
    std::fs::write(&junk, b"not a dump").unwrap();
    assert!(dispatch(&ctx, "backup.restore", json!({"path": junk, "confirm": "RESTORE"})).await.is_err());
    assert!(dispatch(&ctx, "backup.restore", json!({"path": file})).await.is_err());

    sqlx::query("UPDATE products SET ten_hang = 'CHANGED'").execute(&pool).await.unwrap();
    let r = rpc(&ctx, "backup.restore", json!({"path": file, "confirm": "RESTORE"})).await;
    assert!(r["safety_backup"].as_str().unwrap().contains("pre-restore"));
    let p2 = ctx.pool().await;
    let changed: i64 = sqlx::query_scalar("SELECT count(*) FROM products WHERE ten_hang = 'CHANGED'").fetch_one(&p2).await.unwrap();
    assert_eq!(changed, 0);
    assert_eq!(count(p2).await, before);
    assert_integrity(&ctx).await;
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn thu_kho_runs_the_shift_and_staff_rotate(pool: PgPool) {
    let ctx = ctx_for(&pool).await;
    let s = shop(&ctx).await;
    rpc(&ctx, "danhmuc.save_employee", json!({"ma_nv": "TK1", "ten": "Kho", "username": "kho1", "password": "Kho12345", "role": "THU_KHO"})).await;
    rpc(&ctx, "khu.nhan_vien", json!({"khu_id": s.khu_a, "employee_ids": [s.nv1, s.nv2]})).await;
    login(&ctx, "kho1", "Kho12345").await;
    rpc(&ctx, "auth.change_password", json!({"current_password": "Kho12345", "new_password": "Kho54321"})).await;
    let shift_id = rpc(&ctx, "ca.mo", json!({})).await["id"].as_i64().unwrap();
    rpc(&ctx, "kho.post", json!({"loai_phieu": "XUAT_KHO_TONG_SANG_KHU", "tu_vi_tri": s.kho, "den_vi_tri": s.khu_a, "items": [{"product_id": s.nuoc, "so_luong": 10}]})).await;
    // both area staff sell in Khu A; their sales are booked to themselves
    for (u, e) in [("nvan", s.nv1), ("binh", s.nv2)] {
        login(&ctx, u, "Moi12345").await;
        rpc(&ctx, "kho.post", json!({"loai_phieu": "BAN_RA", "tu_vi_tri": s.khu_a, "items": [{"product_id": s.nuoc, "so_luong": 1}]})).await;
        let last: (Option<i64>, Option<i64>) = sqlx::query_as("SELECT employee_id, shift_id FROM vouchers ORDER BY id DESC LIMIT 1").fetch_one(&pool).await.unwrap();
        assert_eq!(last, (Some(e), Some(shift_id)));
    }
    // rotation: Bình moves to Khu B and can no longer sell in Khu A
    login(&ctx, "kho1", "Kho54321").await;
    rpc(&ctx, "khu.nhan_vien", json!({"khu_id": s.khu_b, "employee_ids": [s.nv2]})).await;
    let assigned: Vec<Option<i64>> = sqlx::query_scalar("SELECT khu_id FROM employees WHERE id = ANY($1) ORDER BY id").bind(vec![s.nv1, s.nv2]).fetch_all(&pool).await.unwrap();
    assert_eq!(assigned, vec![Some(s.khu_a), Some(s.khu_b)]);
    login(&ctx, "binh", "Moi12345").await;
    assert!(matches!(rpc_err(&ctx, "kho.post", json!({"loai_phieu": "BAN_RA", "tu_vi_tri": s.khu_a, "items": [{"product_id": s.nuoc, "so_luong": 1}]})).await, AppError::Forbidden(_)));
    login(&ctx, "kho1", "Kho54321").await;

    // end-of-day count of the area without naming anyone: the area owes the shortage
    rpc(&ctx, "kiemke.ghi", json!({"location_id": s.khu_a, "items": [{"product_id": s.nuoc, "so_luong_thuc_te": 7}]})).await;
    let owed = rpc(&ctx, "denhang.list", json!({})).await;
    assert_eq!(owed[0]["location_id"].as_i64(), Some(s.khu_a));
    assert_eq!(owed[0]["so_luong"], 1.0);
    assert_eq!(owed[0]["nhan_vien_ca"], "An, Bình");
    // the area's debt is shared by the staff assigned to it when it was booked (Bình had moved)
    assert_eq!(owed[0]["nguoi_chiu"], json!([{"id": s.nv1, "ten": "An", "ma_nv": "NV1"}]));
    // the warehouse closes the shift: it resets everything but kho tổng and unpaid debts
    assert_eq!(bal(&pool, s.nuoc, s.khu_a).await, 7.0);
    rpc(&ctx, "ca.ket", json!({"shift_id": shift_id})).await;
    assert_eq!((bal(&pool, s.nuoc, s.khu_a).await, bal(&pool, s.nuoc, s.kho).await), (0.0, 97.0));
    let assigned: i64 = sqlx::query_scalar("SELECT count(*) FROM employees WHERE khu_id IS NOT NULL").fetch_one(&pool).await.unwrap();
    assert_eq!(assigned, 0);
    let owed = rpc(&ctx, "denhang.list", json!({})).await;
    assert_eq!((owed[0]["so_luong"].as_f64(), owed[0]["nguoi_chiu"][0]["ten"].as_str()), (Some(1.0), Some("An")));
    let list = rpc(&ctx, "ca.list", json!({})).await;
    let closed = list.as_array().unwrap().iter().find(|x| x["id"].as_i64() == Some(shift_id)).unwrap();
    assert_eq!(closed["da_chot"], true);
    assert!(closed["thoi_gian_ket_thuc"].is_string());
    // manual compensation for an area
    login(&ctx, "admin", "Admin1234").await;
    rpc(&ctx, "denhang.add", json!({"location_id": s.khu_b, "noi_dung": "vỡ 1 ly"})).await;
    assert!(matches!(rpc_err(&ctx, "denhang.add", json!({"noi_dung": "x"})).await, AppError::Validation(_)));
    assert_integrity(&ctx).await;
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn unused_catalog_entries_can_be_deleted(pool: PgPool) {
    let ctx = ctx_for(&pool).await;
    let s = shop(&ctx).await;
    // used ones are kept (history), unused ones go
    let e = rpc_err(&ctx, "danhmuc.delete", json!({"kind": "product", "id": s.nuoc})).await;
    assert!(e.to_string().contains("Hãy dùng Ngưng"), "{e}");
    let tra = rpc(&ctx, "danhmuc.save_product", json!({"ma_hang": "T1", "ten_hang": "Trà", "don_vi_tinh": "ly"})).await["id"].clone();
    rpc(&ctx, "danhmuc.delete", json!({"kind": "product", "id": tra})).await;
    rpc(&ctx, "khu.nhan_vien", json!({"khu_id": s.khu_b, "employee_ids": [s.nv2]})).await;
    rpc(&ctx, "danhmuc.delete", json!({"kind": "location", "id": s.khu_b})).await;
    let cn = rpc(&ctx, "danhmuc.save_location", json!({"ten": "CN 2", "loai": "CHI_NHANH"})).await["id"].clone();
    rpc(&ctx, "danhmuc.delete", json!({"kind": "location", "id": cn})).await;
    assert!(matches!(rpc_err(&ctx, "danhmuc.delete", json!({"kind": "location", "id": s.kho})).await, AppError::Validation(_)));
    // an employee with no vouchers goes with their login; nobody can delete themselves
    rpc(&ctx, "danhmuc.delete", json!({"kind": "employee", "id": s.nv2})).await;
    assert!(matches!(rpc_err(&ctx, "auth.login", json!({"username": "binh", "password": "Moi12345"})).await, AppError::Validation(_)));
    login(&ctx, "admin", "Admin1234").await;
    let names: Vec<String> = sqlx::query_scalar("SELECT ten FROM locations ORDER BY id").fetch_all(&pool).await.unwrap();
    assert_eq!(names.len(), 2, "{names:?}");
    assert_integrity(&ctx).await;
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn admin_customises_role_permissions(pool: PgPool) {
    let ctx = ctx_for(&pool).await;
    let s = shop(&ctx).await;
    rpc(&ctx, "danhmuc.save_employee", json!({"ma_nv": "QL1", "ten": "Lý", "username": "ql1", "password": "Ql123456", "role": "QUAN_LY"})).await;
    let all = rpc(&ctx, "quyen.list", json!({})).await;
    let ql = all["roles"].as_array().unwrap().iter().find(|r| r["code"] == "QUAN_LY").unwrap()["permissions"].clone();
    let mut perms: Vec<String> = serde_json::from_value(ql).unwrap();
    assert!(!perms.contains(&"danhmuc.sua".to_string()));
    // give Quản lý catalog editing and deleting, take reports away
    perms.retain(|p| p != "baocao.xem");
    perms.extend(["danhmuc.sua".to_string(), "danhmuc.xoa".to_string()]);
    rpc(&ctx, "quyen.save", json!({"role": "QUAN_LY", "permissions": perms})).await;
    assert!(matches!(rpc_err(&ctx, "quyen.save", json!({"role": "QUAN_LY", "permissions": ["he_thong"]})).await, AppError::Validation(_)));
    assert!(matches!(rpc_err(&ctx, "quyen.save", json!({"role": "ADMIN", "permissions": []})).await, AppError::Validation(_)));
    login(&ctx, "ql1", "Ql123456").await;
    rpc(&ctx, "auth.change_password", json!({"current_password": "Ql123456", "new_password": "Ql654321"})).await;
    rpc(&ctx, "danhmuc.save_product", json!({"ma_hang": "M1", "ten_hang": "Mới", "don_vi_tinh": "cái"})).await;
    assert!(matches!(rpc_err(&ctx, "baocao.ngay", json!({})).await, AppError::Forbidden(_)));
    // still no way to become or touch an administrator
    assert!(matches!(rpc_err(&ctx, "danhmuc.save_employee", json!({"ma_nv": "X1", "ten": "X", "username": "xadm", "password": "Xadm1234", "role": "ADMIN"})).await, AppError::Forbidden(_)));
    assert!(matches!(rpc_err(&ctx, "quyen.list", json!({})).await, AppError::Forbidden(_)));
    let _ = s;
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn borrowing_and_lending_between_branches(pool: PgPool) {
    let ctx = ctx_for(&pool).await;
    let s = shop(&ctx).await;
    let q1 = rpc(&ctx, "danhmuc.save_location", json!({"ten": "Chi nhánh Q1", "loai": "CHI_NHANH"})).await["id"].as_i64().unwrap();
    let post = |t: &str, tu: i64, den: i64, q: i64| json!({"loai_phieu": t, "tu_vi_tri": tu, "den_vi_tri": den, "items": [{"product_id": s.nuoc, "so_luong": q}]});
    // borrow 30 from Q1, give back 10 → we still owe 20
    rpc(&ctx, "kho.post", post("MUON_VAO", q1, s.kho, 30)).await;
    rpc(&ctx, "kho.post", post("TRA_MUON", s.kho, q1, 10)).await;
    assert_eq!(bal(&pool, s.nuoc, s.kho).await, 120.0);
    assert_eq!(bal(&pool, s.nuoc, q1).await, -20.0);
    // lend 50, 5 come back → net they owe us 25
    rpc(&ctx, "kho.post", post("CHO_MUON", s.kho, q1, 50)).await;
    rpc(&ctx, "kho.post", post("NHAN_TRA", q1, s.kho, 5)).await;
    assert_eq!(bal(&pool, s.nuoc, q1).await, 25.0);
    // cannot lend more than the central warehouse has
    assert!(matches!(rpc_err(&ctx, "kho.post", post("CHO_MUON", s.kho, q1, 1000)).await, AppError::InsufficientStock(_)));
    // branches only appear in borrow/lend vouchers and not in the stock matrix
    let e = rpc_err(&ctx, "kho.post", json!({"loai_phieu": "BAN_RA", "tu_vi_tri": q1, "items": [{"product_id": s.nuoc, "so_luong": 1}]})).await;
    assert!(e.to_string().contains("chỉ dùng trong phiếu mượn/trả"), "{e}");
    assert!(matches!(rpc_err(&ctx, "kho.post", post("MUON_VAO", s.khu_a, s.kho, 1)).await, AppError::Validation(_)));
    let all = rpc(&ctx, "kho.stock", json!({})).await;
    assert!(all.as_array().unwrap().iter().all(|r| r["location_id"].as_i64() != Some(q1)));
    assert_eq!(rpc(&ctx, "kho.stock", json!({"location_id": q1})).await[0]["so_luong_ton"], 25.0);
    // reconciliation of the central warehouse accounts for it
    let rec = rpc(&ctx, "baocao.doi_chieu", json!({"location_id": s.kho})).await;
    let w = rec.as_array().unwrap().iter().find(|x| x["product_id"] == s.nuoc).unwrap();
    assert_eq!((w["muon_tra"].as_f64(), w["ton_ly_thuyet"].as_f64()), (Some(-25.0), Some(75.0)));
    // staff cannot borrow
    login(&ctx, "nvan", "Moi12345").await;
    assert!(matches!(rpc_err(&ctx, "kho.post", post("MUON_VAO", q1, s.kho, 1)).await, AppError::Forbidden(_)));
    login(&ctx, "admin", "Admin1234").await;
    assert_integrity(&ctx).await;
}

/// A backup made by an older version restores into this version and is upgraded by the migrations.
#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn backup_from_an_older_version_restores_and_upgrades(pool: PgPool) {
    if which("pg_dump").is_none() && std::env::var_os("WMS_PG_BIN_DIR").is_none() {
        eprintln!("skipping: pg_dump not found (set WMS_PG_BIN_DIR)");
        return;
    }
    // an "old" database at the v0.3 schema (migrations up to 20261203), with some data
    let ctx = ctx_for(&pool).await;
    let old_name = format!("wms_old_{}", Uuid::new_v4().simple());
    sqlx::query(&format!("CREATE DATABASE {old_name}")).execute(&pool).await.unwrap();
    let mut old_cfg = ctx.db.clone();
    old_cfg.database = old_name.clone();
    let url = std::env::var("DATABASE_URL").unwrap();
    let old_url = format!("{}/{old_name}", url.rsplit_once('/').unwrap().0);
    let old_pool = PgPool::connect(&old_url).await.unwrap();
    let mut old = sqlx::migrate::Migrator::new(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/migrations"))).await.unwrap();
    old.migrations = std::borrow::Cow::Owned(old.migrations.iter().filter(|m| m.version <= 20261203000001).cloned().collect());
    old.run(&old_pool).await.unwrap();
    sqlx::query("INSERT INTO products (ma_hang, ten_hang, don_vi_tinh) VALUES ('OLD1', 'Hàng bản cũ', 'cái')").execute(&old_pool).await.unwrap();
    let kho: i64 = sqlx::query_scalar("SELECT id FROM locations WHERE loai = 'KHO_TONG'").fetch_one(&old_pool).await.unwrap();
    let khu: i64 = sqlx::query_scalar("INSERT INTO locations (ten, loai) VALUES ('Khu cũ', 'KHU_LAU') RETURNING id").fetch_one(&old_pool).await.unwrap();
    let emp: i64 = sqlx::query_scalar("INSERT INTO employees (ma_nv, ten) VALUES ('NVC', 'Nhân viên cũ') RETURNING id").fetch_one(&old_pool).await.unwrap();
    let shift: i64 = sqlx::query_scalar("INSERT INTO shifts (employee_id, khu_id, ngay) VALUES ($1, $2, current_date) RETURNING id").bind(emp).bind(khu).fetch_one(&old_pool).await.unwrap();
    sqlx::query("INSERT INTO shift_members (shift_id, employee_id) VALUES ($1, $2)").bind(shift).bind(emp).execute(&old_pool).await.unwrap();
    let _ = kho;
    old_pool.close().await;
    let file = ctx.backup_dir.join("old.wmsbak");
    backup::backup(&old_cfg, &file).await.unwrap();

    // the current database has newer data; restoring the old file replaces it and upgrades it
    rpc(&ctx, "auth.setup", json!({"username": "admin", "full_name": "A", "password": "Admin1234"})).await;
    rpc(&ctx, "system.sample_data", json!({})).await;
    rpc(&ctx, "backup.restore", json!({"path": file, "confirm": "RESTORE"})).await;
    let p2 = ctx.pool().await;
    let names: Vec<String> = sqlx::query_scalar("SELECT ten_hang FROM products").fetch_all(&p2).await.unwrap();
    assert_eq!(names, vec!["Hàng bản cũ".to_string()]);
    let latest: i64 = sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations").fetch_one(&p2).await.unwrap();
    assert_eq!(latest, db::MIGRATOR.migrations.last().unwrap().version);
    // upgraded the old data: the open area shift was closed, the employee assigned to their area
    let (open, assigned): (i64, Option<i64>) = sqlx::query_as("SELECT (SELECT count(*) FROM shifts WHERE NOT da_chot), (SELECT khu_id FROM employees WHERE ma_nv = 'NVC')").fetch_one(&p2).await.unwrap();
    assert_eq!((open, assigned), (0, Some(khu)));
    sqlx::query(&format!("DROP DATABASE {old_name}")).execute(&p2).await.unwrap();
}

#[sqlx::test(migrator = "wms_core::db::MIGRATOR")]
async fn returning_unreported_goods_books_the_receipt_and_fines_the_area(pool: PgPool) {
    let ctx = ctx_for(&pool).await;
    let s = shop(&ctx).await;
    rpc(&ctx, "khu.nhan_vien", json!({"khu_id": s.khu_a, "employee_ids": [s.nv1]})).await;
    rpc(&ctx, "denhang.muc_phat", json!({"so_tien": 25000})).await;
    login(&ctx, "nvan", "Moi12345").await;
    rpc(&ctx, "kho.post", json!({"loai_phieu": "XUAT_KHO_TONG_SANG_KHU", "tu_vi_tri": s.kho, "den_vi_tri": s.khu_a, "items": [{"product_id": s.nuoc, "so_luong": 2}]})).await;
    let ret = |rid: Uuid, flag: bool| json!({"loai_phieu": "TRA_VE_KHO_TONG", "tu_vi_tri": s.khu_a, "den_vi_tri": s.kho, "request_id": rid, "nhap_khong_bao": flag,
        "items": [{"product_id": s.nuoc, "so_luong": 5}, {"product_id": s.banh, "so_luong": 3}]});
    // without confirming, the shortage is refused as before
    assert!(matches!(rpc_err(&ctx, "kho.post", ret(Uuid::new_v4(), false)).await, AppError::InsufficientStock(_)));
    assert!(rpc(&ctx, "denhang.phat", json!({})).await.as_array().unwrap().is_empty());

    let rid = Uuid::new_v4();
    let r = rpc(&ctx, "kho.post", ret(rid, true)).await;
    assert_eq!(r["phat"]["so_tien"], 25000, "{r}");
    assert!(r["phat"]["hang"].as_str().unwrap().contains("Nước suối × 3"), "{r}");
    // a retry of the same request posts nothing more
    rpc(&ctx, "kho.post", ret(rid, true)).await;
    assert_eq!((bal(&pool, s.nuoc, s.khu_a).await, bal(&pool, s.banh, s.khu_a).await), (0.0, 0.0));
    assert_eq!((bal(&pool, s.nuoc, s.kho).await, bal(&pool, s.banh, s.kho).await), (100.0, 100.0));
    let phat = rpc(&ctx, "denhang.phat", json!({})).await;
    assert_eq!((phat[0]["location_id"].as_i64(), phat[0]["so_lan"].as_i64(), phat[0]["so_tien"].as_f64()), (Some(s.khu_a), Some(1), Some(25000.0)), "{phat}");
    // another area's staff do not see it
    login(&ctx, "admin", "Admin1234").await;
    rpc(&ctx, "khu.nhan_vien", json!({"khu_id": s.khu_b, "employee_ids": [s.nv2]})).await;
    login(&ctx, "binh", "Moi12345").await;
    assert!(rpc(&ctx, "denhang.phat", json!({})).await.as_array().unwrap().is_empty());

    // owed by the area, until marked paid
    login(&ctx, "admin", "Admin1234").await;
    let list = rpc(&ctx, "denhang.list", json!({})).await;
    let fine = list.as_array().unwrap().iter().find(|c| c["phat"] == true).unwrap().clone();
    assert_eq!((fine["location_id"].as_i64(), fine["employee_id"].is_null()), (Some(s.khu_a), true));
    rpc(&ctx, "denhang.update", json!({"id": fine["id"], "da_dong": true})).await;
    assert!(rpc(&ctx, "denhang.phat", json!({})).await.as_array().unwrap().is_empty());
    // 0 turns the fine off; the missing receipt is still booked
    rpc(&ctx, "denhang.muc_phat", json!({"so_tien": 0})).await;
    let r = rpc(&ctx, "kho.post", ret(Uuid::new_v4(), true)).await;
    assert_eq!(r["phat"]["so_tien"], 0, "{r}");
    assert!(rpc(&ctx, "denhang.phat", json!({})).await.as_array().unwrap().is_empty());
    assert_integrity(&ctx).await;
}
