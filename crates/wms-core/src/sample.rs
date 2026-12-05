//! Sample data matching the customer's demo, created through the normal posting code
//! (one transaction) so every stock movement is a real voucher.

use chrono::Duration;
use serde_json::json;
use sqlx::PgPool;

use crate::auth::{hash_password, CurrentUser};
use crate::error::{AppError, AppResult};
use crate::kho::{self, CountInput, ItemInput, VoucherInput};

/// Password of the sample accounts; they must change it at first login.
pub const SAMPLE_PASSWORD: &str = "kho12345";

fn items(v: &[(i64, i64)]) -> Vec<ItemInput> {
    v.iter().map(|&(p, q)| ItemInput { product_id: p, so_luong: json!(q) }).collect()
}

fn voucher(loai: &str, tu: Option<i64>, den: Option<i64>, shift: Option<i64>, note: Option<&str>, lines: Vec<ItemInput>) -> VoucherInput {
    VoucherInput {
        loai_phieu: loai.into(),
        tu_vi_tri: tu,
        den_vi_tri: den,
        employee_id: None,
        shift_id: shift,
        ghi_chu: note.map(String::from),
        items: lines,
        request_id: None,
        nhap_khong_bao: false,
        ngay: None,
    }
}

pub async fn load(pool: &PgPool, user: &CurrentUser) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    let n: i64 = sqlx::query_scalar("SELECT (SELECT count(*) FROM products) + (SELECT count(*) FROM employees)").fetch_one(&mut *tx).await?;
    if n > 0 {
        return Err(AppError::Conflict("Chỉ nạp được dữ liệu mẫu khi chưa có sản phẩm và nhân viên".into()));
    }
    let kho = kho::kho_tong_id(&mut tx).await?;
    sqlx::query("UPDATE locations SET ten = 'Kho tổng (Sảnh)' WHERE id = $1").bind(kho).execute(&mut *tx).await?;
    let mut khu = Vec::new();
    for ten in ["Lầu 1 - Khu A", "Lầu 1 - Khu B", "Lầu 2 - Food court", "Lầu 3 - Cafe"] {
        let id: i64 = sqlx::query_scalar("INSERT INTO locations (ten, loai) VALUES ($1, 'KHU_LAU') RETURNING id").bind(ten).fetch_one(&mut *tx).await?;
        khu.push(id);
    }
    for ten in ["Chi nhánh Quận 1", "Chi nhánh Thủ Đức"] {
        sqlx::query("INSERT INTO locations (ten, loai) VALUES ($1, 'CHI_NHANH')").bind(ten).execute(&mut *tx).await?;
    }
    let products = [
        ("NS001", "Nước suối Aquafina 500ml", "chai"),
        ("NS002", "Nước suối Lavie 1.5L", "chai"),
        ("NN001", "Coca-Cola lon 330ml", "lon"),
        ("NN002", "Pepsi lon 330ml", "lon"),
        ("NN003", "Trà xanh 0 độ 455ml", "chai"),
        ("NN004", "Sting dâu 330ml", "chai"),
        ("BK001", "Bánh mì que", "cái"),
        ("BK002", "Bánh Chocopie hộp 2 cái", "hộp"),
        ("SN001", "Snack khoai tây Lay's", "gói"),
        ("KE001", "Kẹo cao su Doublemint", "thanh"),
        ("CF001", "Cà phê hạt rang", "kg"),
        ("SU001", "Sữa tươi Vinamilk 180ml", "hộp"),
    ];
    let mut pid = Vec::new();
    for (ma, ten, dvt) in products {
        let id: i64 = sqlx::query_scalar("INSERT INTO products (ma_hang, ten_hang, don_vi_tinh) VALUES ($1,$2,$3) RETURNING id")
            .bind(ma)
            .bind(ten)
            .bind(dvt)
            .fetch_one(&mut *tx)
            .await?;
        pid.push(id);
    }
    let p = |i: usize| pid[i - 1];
    let hash = hash_password(SAMPLE_PASSWORD)?;
    let staff = [
        ("NV001", "Nguyễn Văn An", Some(("nv01", "NHAN_VIEN"))),
        ("NV002", "Trần Thị Bình", Some(("nv02", "NHAN_VIEN"))),
        ("NV003", "Lê Hoàng Cường", Some(("nv03", "NHAN_VIEN"))),
        ("TK001", "Phạm Thủ Kho", Some(("thukho", "THU_KHO"))),
        ("QL001", "Võ Quản Lý", Some(("quanly", "QUAN_LY"))),
    ];
    let mut emp = Vec::new();
    for (ma, ten, account) in staff {
        let id: i64 = sqlx::query_scalar("INSERT INTO employees (ma_nv, ten) VALUES ($1,$2) RETURNING id").bind(ma).bind(ten).fetch_one(&mut *tx).await?;
        emp.push(id);
        if let Some((username, role)) = account {
            let taken: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE lower(username) = $1)").bind(username).fetch_one(&mut *tx).await?;
            if taken {
                continue;
            }
            sqlx::query(
                "WITH u AS (INSERT INTO users (username, full_name, password_hash, must_change_password, employee_id)
                            VALUES ($1,$2,$3,true,$4) RETURNING id)
                 INSERT INTO user_roles (user_id, role_id) SELECT u.id, r.id FROM u, roles r WHERE r.code = $5",
            )
            .bind(username)
            .bind(ten)
            .bind(&hash)
            .bind(id)
            .bind(role)
            .execute(&mut *tx)
            .await?;
        }
    }

    let today = kho::today();
    let yesterday = today - Duration::days(1);
    let mut first = voucher("NHAP_KHO_TONG", None, Some(kho), None, Some("Nhập đầu kỳ từ NCC"),
        products.iter().enumerate().map(|(i, (_, _, dvt))| ItemInput { product_id: pid[i], so_luong: json!(if *dvt == "kg" { 20 } else { 200 }) }).collect());
    first.ngay = Some(yesterday);
    kho::post_tx(&mut tx, user, &first, true).await?;

    // yesterday: the warehouse's working shift; Nguyễn Văn An sold at Khu A, the area was counted at the end of the day (one shortage)
    let shift = |ngay, hours: i32| {
        sqlx::query_scalar::<_, i64>(
            "INSERT INTO shifts (khu_id, ngay, bat_dau, opened_by, employee_id) VALUES ($1,$2, now() - make_interval(hours => $3), $4, $5) RETURNING id",
        )
        .bind(kho)
        .bind(ngay)
        .bind(hours)
        .bind(user.id)
        .bind(user.employee_id)
    };
    let s1 = shift(yesterday, 27).fetch_one(&mut *tx).await?;
    let mut v = voucher("XUAT_KHO_TONG_SANG_KHU", Some(kho), Some(khu[0]), Some(s1), Some("Nhận hàng đầu ngày"), items(&[(p(1), 48), (p(3), 24), (p(7), 30)]));
    v.employee_id = Some(emp[0]);
    kho::post_tx(&mut tx, user, &v, true).await?;
    let mut v = voucher("BAN_RA", Some(khu[0]), None, Some(s1), None, items(&[(p(1), 30), (p(3), 15), (p(7), 22)]));
    v.employee_id = Some(emp[0]);
    kho::post_tx(&mut tx, user, &v, true).await?;
    let counts = [
        CountInput { product_id: p(1), so_luong_thuc_te: json!(16) },
        CountInput { product_id: p(7), so_luong_thuc_te: json!(5) },
    ];
    kho::return_area_tx(&mut tx, user, khu[0], &counts).await?;
    sqlx::query("UPDATE shifts SET da_chot = true, ket_thuc = now() - interval '16 hours', closed_by = $2 WHERE id = $1").bind(s1).bind(user.id).execute(&mut *tx).await?;

    // today: the shift is open; Trần Thị Bình and Lê Hoàng Cường work at Khu B
    let s2 = shift(today, 3).fetch_one(&mut *tx).await?;
    let mut v = voucher("XUAT_KHO_TONG_SANG_KHU", Some(kho), Some(khu[1]), Some(s2), Some("Nhận hàng đầu ngày"), items(&[(p(2), 24), (p(4), 36), (p(9), 20)]));
    v.employee_id = Some(emp[1]);
    kho::post_tx(&mut tx, user, &v, true).await?;
    let mut v = voucher("BAN_RA", Some(khu[1]), None, Some(s2), None, items(&[(p(4), 14), (p(9), 6)]));
    v.employee_id = Some(emp[2]);
    kho::post_tx(&mut tx, user, &v, true).await?;

    // area assignments: An works Khu A, Bình and Cường Khu B
    for (e, k) in [(emp[0], khu[0]), (emp[1], khu[1]), (emp[2], khu[1])] {
        sqlx::query("UPDATE employees SET khu_id = $2 WHERE id = $1").bind(e).bind(k).execute(&mut *tx).await?;
    }
    crate::audit::log(&mut tx, Some(user.id), "SAMPLE_DATA", "system", None, json!({})).await?;
    tx.commit().await?;
    Ok(())
}
