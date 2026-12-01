//! Stock engine for the branch warehouse model: one central warehouse (KHO_TONG) and
//! sales areas (KHU_LAU). Every stock change is a voucher (phiếu) whose lines move a
//! quantity from `tu_vi_tri` to `den_vi_tri`; vouchers are append-only (DB trigger).
//!
//! Posting runs in one transaction: validate, resolve the shift, lock the affected
//! `stock_balances` rows in a fixed order (no deadlocks), check stock, write the voucher.

use std::collections::BTreeMap;
use std::str::FromStr;

use chrono::NaiveDate;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::auth::CurrentUser;
use crate::error::{validation, AppError, AppResult};

#[derive(Clone, Copy, PartialEq)]
enum Side {
    None,
    KhoTong,
    KhuLau,
    Any,
    Opt,
    ChiNhanh,
}

pub struct VoucherType {
    pub code: &'static str,
    pub label: &'static str,
    prefix: &'static str,
    tu: Side,
    den: Side,
    /// Selling / moving more than recorded is allowed (stock goes negative, fixed at shift close).
    vuot_ton: bool,
}

pub const TYPES: &[VoucherType] = &[
    VoucherType { code: "NHAP_KHO_TONG", label: "Nhập kho tổng", prefix: "PN", tu: Side::None, den: Side::KhoTong, vuot_ton: false },
    VoucherType { code: "XUAT_KHO_TONG_SANG_KHU", label: "Xuất sang khu", prefix: "PX", tu: Side::KhoTong, den: Side::KhuLau, vuot_ton: false },
    VoucherType { code: "LUAN_CHUYEN", label: "Luân chuyển", prefix: "LC", tu: Side::KhuLau, den: Side::KhuLau, vuot_ton: true },
    VoucherType { code: "BAN_RA", label: "Bán ra", prefix: "PB", tu: Side::Any, den: Side::None, vuot_ton: true },
    VoucherType { code: "TRA_VE_KHO_TONG", label: "Trả về kho tổng", prefix: "PR", tu: Side::KhuLau, den: Side::KhoTong, vuot_ton: false },
    VoucherType { code: "THAT_THOAT", label: "Thất thoát", prefix: "PT", tu: Side::Any, den: Side::None, vuot_ton: false },
    VoucherType { code: "DIEU_CHINH", label: "Điều chỉnh", prefix: "DC", tu: Side::Opt, den: Side::Opt, vuot_ton: false },
    // Between branches: the CHI_NHANH location's balance is what that branch owes us
    // (positive: we lent; negative: we borrowed). It is a ledger, never stock-limited.
    VoucherType { code: "MUON_VAO", label: "Mượn hàng", prefix: "MV", tu: Side::ChiNhanh, den: Side::KhoTong, vuot_ton: false },
    VoucherType { code: "TRA_MUON", label: "Trả hàng mượn", prefix: "TM", tu: Side::KhoTong, den: Side::ChiNhanh, vuot_ton: false },
    VoucherType { code: "CHO_MUON", label: "Cho mượn", prefix: "CM", tu: Side::KhoTong, den: Side::ChiNhanh, vuot_ton: false },
    VoucherType { code: "NHAN_TRA", label: "Nhận trả", prefix: "NT", tu: Side::ChiNhanh, den: Side::KhoTong, vuot_ton: false },
];

fn voucher_type(code: &str) -> AppResult<&'static VoucherType> {
    TYPES.iter().find(|t| t.code == code).ok_or_else(|| validation(format!("Loại phiếu không hợp lệ: {code}")))
}

/// Business date on this machine (the app runs on the shop's own PC).
pub fn today() -> NaiveDate {
    chrono::Local::now().date_naive()
}

/// Quantity from JSON (number or numeric string), max 3 decimals.
pub fn parse_qty(v: &Value) -> AppResult<Decimal> {
    let s = match v {
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.trim().replace(',', "."),
        _ => return Err(validation("Số lượng không hợp lệ")),
    };
    Decimal::from_str(&s)
        .or_else(|_| Decimal::from_scientific(&s))
        .map(|d| d.round_dp(3).normalize())
        .map_err(|_| validation(format!("Số lượng không hợp lệ: {s}")))
}

pub fn num(d: Decimal) -> Value {
    json!(d.to_f64().unwrap_or(0.0))
}

#[derive(Deserialize)]
pub struct ItemInput {
    pub product_id: i64,
    pub so_luong: Value,
}

#[derive(Deserialize)]
pub struct VoucherInput {
    pub loai_phieu: String,
    #[serde(default)]
    pub tu_vi_tri: Option<i64>,
    #[serde(default)]
    pub den_vi_tri: Option<i64>,
    #[serde(default)]
    pub employee_id: Option<i64>,
    #[serde(default)]
    pub shift_id: Option<i64>,
    #[serde(default)]
    pub ghi_chu: Option<String>,
    pub items: Vec<ItemInput>,
    #[serde(default)]
    pub request_id: Option<Uuid>,
    /// Back-dating, only honoured for internal vouchers without a shift (sample data).
    #[serde(skip)]
    pub ngay: Option<NaiveDate>,
}

pub struct Posted {
    pub voucher_id: i64,
    pub so_phieu: String,
    pub loai_phieu: &'static str,
    pub ngay: NaiveDate,
    pub shift_id: Option<i64>,
    pub lines: Vec<(i64, Decimal)>,
}

impl Posted {
    pub fn json(&self) -> Value {
        json!({"so_phieu": self.so_phieu, "loai_phieu": self.loai_phieu, "ngay": self.ngay, "shift_id": self.shift_id})
    }
}

struct Loc {
    id: i64,
    ten: String,
    loai: String,
    cho_phep_ton_am: bool,
    dang_hoat_dong: bool,
}

async fn load_loc(conn: &mut PgConnection, id: i64, what: &str) -> AppResult<Loc> {
    let r: Option<(i64, String, String, bool, bool)> =
        sqlx::query_as("SELECT id, ten, loai, cho_phep_ton_am, dang_hoat_dong FROM locations WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *conn)
            .await?;
    let (id, ten, loai, cho_phep_ton_am, dang_hoat_dong) = r.ok_or_else(|| validation(format!("Không tìm thấy {what}")))?;
    Ok(Loc { id, ten, loai, cho_phep_ton_am, dang_hoat_dong })
}

pub async fn kho_tong_id(conn: &mut PgConnection) -> AppResult<i64> {
    Ok(sqlx::query_scalar("SELECT id FROM locations WHERE loai = 'KHO_TONG'").fetch_one(&mut *conn).await?)
}

fn check_side(t: &VoucherType, side: Side, loc: Option<&Loc>, tu: bool) -> AppResult<()> {
    let what = if tu { "Nơi xuất" } else { "Nơi nhận" };
    match (side, loc) {
        (Side::None, Some(_)) => Err(validation(format!("{}: {what} phải để trống", t.label))),
        (Side::None, None) | (Side::Opt, None) => Ok(()),
        (_, None) => Err(validation(format!("{}: thiếu {}", t.label, what.to_lowercase()))),
        (_, Some(l)) if !l.dang_hoat_dong => Err(validation(format!("{} đã ngưng hoạt động", l.ten))),
        (Side::KhoTong, Some(l)) if l.loai != "KHO_TONG" => Err(validation(format!("{}: {what} phải là kho tổng", t.label))),
        (Side::KhuLau, Some(l)) if l.loai != "KHU_LAU" => Err(validation(format!("{}: {what} phải là khu/lầu", t.label))),
        (Side::ChiNhanh, Some(l)) if l.loai != "CHI_NHANH" => Err(validation(format!("{}: {what} phải là chi nhánh khác", t.label))),
        (s, Some(l)) if s != Side::ChiNhanh && l.loai == "CHI_NHANH" => Err(validation(format!("{}: chi nhánh khác chỉ dùng trong phiếu mượn/trả", t.label))),
        _ => Ok(()),
    }
}

#[derive(Clone, Copy)]
struct Shift {
    id: i64,
    employee_id: i64,
    khu_id: i64,
    ngay: NaiveDate,
    da_chot: bool,
}

async fn shift_by_id(conn: &mut PgConnection, id: i64) -> AppResult<Option<Shift>> {
    let r: Option<(i64, i64, i64, NaiveDate, bool)> =
        sqlx::query_as("SELECT id, employee_id, khu_id, ngay, da_chot FROM shifts WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *conn)
            .await?;
    Ok(r.map(|(id, employee_id, khu_id, ngay, da_chot)| Shift { id, employee_id, khu_id, ngay, da_chot }))
}

async fn open_shift_of_khu(conn: &mut PgConnection, khu_id: i64) -> AppResult<Option<Shift>> {
    let id: Option<i64> = sqlx::query_scalar("SELECT id FROM shifts WHERE khu_id = $1 AND NOT da_chot").bind(khu_id).fetch_optional(&mut *conn).await?;
    match id {
        Some(id) => shift_by_id(conn, id).await,
        None => Ok(None),
    }
}

/// The open shift the employee works in (as a member; the leader is a member too).
async fn open_shift_of_employee(conn: &mut PgConnection, employee_id: i64) -> AppResult<Option<Shift>> {
    let id: Option<i64> = sqlx::query_scalar(
        "SELECT s.id FROM shifts s JOIN shift_members m ON m.shift_id = s.id WHERE m.employee_id = $1 AND NOT s.da_chot LIMIT 1",
    )
    .bind(employee_id)
    .fetch_optional(&mut *conn)
    .await?;
    match id {
        Some(id) => shift_by_id(conn, id).await,
        None => Ok(None),
    }
}

async fn is_member(conn: &mut PgConnection, shift_id: i64, employee_id: Option<i64>) -> AppResult<bool> {
    Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM shift_members WHERE shift_id = $1 AND employee_id = $2)")
        .bind(shift_id)
        .bind(employee_id)
        .fetch_one(&mut *conn)
        .await?)
}

/// Validates and posts one voucher inside the caller's transaction.
/// `internal` vouchers are generated by the system (shift close, counts, opening a shift):
/// the role/shift-scope checks were done by the caller.
pub async fn post_tx(conn: &mut PgConnection, user: &CurrentUser, v: &VoucherInput, internal: bool) -> AppResult<Posted> {
    let t = voucher_type(&v.loai_phieu)?;
    if let Some(rid) = v.request_id {
        let done: Option<(i64, String, NaiveDate, Option<i64>)> =
            sqlx::query_as("SELECT id, so_phieu, ngay, shift_id FROM vouchers WHERE request_id = $1")
                .bind(rid)
                .fetch_optional(&mut *conn)
                .await?;
        if let Some((voucher_id, so_phieu, ngay, shift_id)) = done {
            return Ok(Posted { voucher_id, so_phieu, loai_phieu: t.code, ngay, shift_id, lines: vec![] });
        }
    }

    // ---- locations
    let tu = match v.tu_vi_tri {
        Some(id) => Some(load_loc(conn, id, "nơi xuất").await?),
        None => None,
    };
    let den = match v.den_vi_tri {
        Some(id) => Some(load_loc(conn, id, "nơi nhận").await?),
        None => None,
    };
    check_side(t, t.tu, tu.as_ref(), true)?;
    check_side(t, t.den, den.as_ref(), false)?;
    if let (Some(a), Some(b)) = (&tu, &den) {
        if a.id == b.id {
            return Err(validation("Nơi xuất và nơi nhận phải khác nhau"));
        }
    }
    let ghi_chu = v.ghi_chu.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    if t.code == "DIEU_CHINH" {
        if tu.is_some() == den.is_some() {
            return Err(validation("Điều chỉnh: chọn đúng một trong nơi xuất (giảm) hoặc nơi nhận (tăng)"));
        }
        if ghi_chu.is_none() {
            return Err(validation("Phiếu điều chỉnh bắt buộc ghi lý do"));
        }
    }
    // a loss in an area is owed by the area (khu đền hàng); elsewhere by a person
    let khu_owes = tu.as_ref().is_some_and(|l| l.loai == "KHU_LAU");
    if t.code == "THAT_THOAT" && v.employee_id.is_none() && !khu_owes {
        return Err(validation("Thất thoát tại kho tổng phải gán cho một nhân viên"));
    }

    // ---- lines (same product twice is merged)
    if v.items.is_empty() {
        return Err(validation("Phiếu chưa có sản phẩm nào"));
    }
    if v.items.len() > 1000 {
        return Err(validation("Phiếu có quá nhiều dòng"));
    }
    let mut lines: BTreeMap<i64, Decimal> = BTreeMap::new();
    let mut names: BTreeMap<i64, String> = BTreeMap::new();
    for it in &v.items {
        let r: Option<(String, bool)> = sqlx::query_as("SELECT ten_hang, dang_hoat_dong FROM products WHERE id = $1")
            .bind(it.product_id)
            .fetch_optional(&mut *conn)
            .await?;
        let (ten, active) = r.ok_or_else(|| validation(format!("Không tìm thấy sản phẩm #{}", it.product_id)))?;
        if !active {
            return Err(validation(format!("{ten} đã ngưng kinh doanh")));
        }
        let q = parse_qty(&it.so_luong)?;
        if q <= Decimal::ZERO {
            return Err(validation(format!("Số lượng của {ten} phải lớn hơn 0")));
        }
        *lines.entry(it.product_id).or_default() += q;
        names.insert(it.product_id, ten);
    }

    // ---- role and shift scope
    let mut shift: Option<Shift> = None;
    let mut acting_emp: Option<i64> = None;
    if !internal {
        user.require(&format!("phieu.{}", t.code)).map_err(|_| AppError::Forbidden("Bạn không có quyền tạo loại phiếu này".into()))?;
        if !user.has("phieu.ngoai_ca") {
            let emp = user.employee_id.ok_or_else(|| AppError::Forbidden("Tài khoản chưa gắn với nhân viên".into()))?;
            let s = open_shift_of_employee(conn, emp).await?.ok_or_else(|| AppError::Conflict("Bạn cần mở ca trước khi thao tác".into()))?;
            let own = match t.code {
                "XUAT_KHO_TONG_SANG_KHU" => v.den_vi_tri == Some(s.khu_id),
                "LUAN_CHUYEN" | "BAN_RA" | "TRA_VE_KHO_TONG" => v.tu_vi_tri == Some(s.khu_id),
                _ => false,
            };
            if !own {
                return Err(AppError::Forbidden("Nhân viên ca chỉ được thao tác trên khu của ca mình".into()));
            }
            shift = Some(s);
            acting_emp = Some(emp);
        }
    }
    // only the system and staff working outside shifts may pick the shift / employee explicitly
    let trusted = internal || user.has("phieu.ngoai_ca");
    if let Some(id) = v.shift_id.filter(|_| trusted) {
        shift = Some(shift_by_id(conn, id).await?.ok_or_else(|| validation("Không tìm thấy ca"))?);
    }
    if shift.is_none() {
        let khu = [&tu, &den].into_iter().flatten().find(|l| l.loai == "KHU_LAU").map(|l| l.id);
        if let Some(khu) = khu {
            shift = open_shift_of_khu(conn, khu).await?;
        }
    }
    let input_emp = v.employee_id.filter(|_| trusted);
    let (ngay, employee_id, shift_id) = match shift {
        Some(s) if s.da_chot => return Err(AppError::Conflict("Ca đã chốt, không thể ghi thêm phiếu".into())),
        Some(s) => (s.ngay, input_emp.or(acting_emp).or(Some(s.employee_id)), Some(s.id)),
        None => (v.ngay.filter(|_| internal).unwrap_or_else(today), input_emp.or(user.employee_id), None),
    };

    // ---- stock: lock rows in (product, location) order, then check and update
    let mut deltas: BTreeMap<(i64, i64), Decimal> = BTreeMap::new();
    for (&p, &q) in &lines {
        if let Some(l) = &tu {
            *deltas.entry((p, l.id)).or_default() -= q;
        }
        if let Some(l) = &den {
            *deltas.entry((p, l.id)).or_default() += q;
        }
    }
    let mut short = Vec::new();
    for (&(p, loc), &d) in &deltas {
        sqlx::query("INSERT INTO stock_balances (product_id, location_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
            .bind(p)
            .bind(loc)
            .execute(&mut *conn)
            .await?;
        let cur: Decimal = sqlx::query_scalar("SELECT so_luong FROM stock_balances WHERE product_id = $1 AND location_id = $2 FOR UPDATE")
            .bind(p)
            .bind(loc)
            .fetch_one(&mut *conn)
            .await?;
        let after = cur + d;
        let l = [&tu, &den].into_iter().flatten().find(|l| l.id == loc).expect("delta location is tu or den");
        if d < Decimal::ZERO && after < Decimal::ZERO && !t.vuot_ton && !l.cho_phep_ton_am && l.loai != "CHI_NHANH" {
            short.push(format!("{} tại {}: còn {}, cần {}", names[&p], l.ten, cur.normalize(), (-d).normalize()));
            continue;
        }
        sqlx::query("UPDATE stock_balances SET so_luong = $3 WHERE product_id = $1 AND location_id = $2")
            .bind(p)
            .bind(loc)
            .bind(after)
            .execute(&mut *conn)
            .await?;
    }
    if !short.is_empty() {
        return Err(AppError::InsufficientStock(format!("Không đủ hàng:\n{}", short.join("\n"))));
    }

    // ---- voucher
    let so_phieu = next_no(conn, t.prefix, ngay).await?;
    let voucher_id: i64 = sqlx::query_scalar(
        "INSERT INTO vouchers (so_phieu, loai_phieu, ngay, tu_vi_tri, den_vi_tri, employee_id, shift_id, ghi_chu, request_id, created_by)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) RETURNING id",
    )
    .bind(&so_phieu)
    .bind(t.code)
    .bind(ngay)
    .bind(tu.as_ref().map(|l| l.id))
    .bind(den.as_ref().map(|l| l.id))
    .bind(employee_id)
    .bind(shift_id)
    .bind(&ghi_chu)
    .bind(v.request_id)
    .bind(user.id)
    .fetch_one(&mut *conn)
    .await?;
    for (&p, &q) in &lines {
        let line_id: i64 = sqlx::query_scalar("INSERT INTO voucher_lines (voucher_id, product_id, so_luong) VALUES ($1,$2,$3) RETURNING id")
            .bind(voucher_id)
            .bind(p)
            .bind(q)
            .fetch_one(&mut *conn)
            .await?;
        if t.code == "THAT_THOAT" {
            sqlx::query(
                "INSERT INTO compensations (employee_id, location_id, ngay, voucher_line_id, product_id, so_luong) VALUES ($1,$2,$3,$4,$5,$6)",
            )
            .bind(if khu_owes { None } else { employee_id })
            .bind(tu.as_ref().filter(|_| khu_owes).map(|l| l.id))
            .bind(ngay)
            .bind(line_id)
            .bind(p)
            .bind(q)
            .execute(&mut *conn)
            .await?;
        }
    }
    Ok(Posted { voucher_id, so_phieu, loai_phieu: t.code, ngay, shift_id, lines: lines.into_iter().collect() })
}

/// `PB-20261202-000007`: per-day counter, allocated under the upsert's row lock.
async fn next_no(conn: &mut PgConnection, prefix: &str, ngay: NaiveDate) -> AppResult<String> {
    let day: i32 = ngay.format("%Y%m%d").to_string().parse().unwrap_or_default();
    let n: i64 = sqlx::query_scalar(
        "INSERT INTO document_sequences (prefix, year, last_value) VALUES ($1, $2, 1)
         ON CONFLICT (prefix, year) DO UPDATE SET last_value = document_sequences.last_value + 1
         RETURNING last_value",
    )
    .bind(prefix)
    .bind(day)
    .fetch_one(&mut *conn)
    .await?;
    Ok(format!("{prefix}-{day}-{n:06}"))
}

pub async fn post(pool: &PgPool, user: &CurrentUser, v: VoucherInput) -> AppResult<Value> {
    let mut tx = pool.begin().await?;
    let r = post_tx(&mut tx, user, &v, false).await?;
    tx.commit().await?;
    Ok(r.json())
}

// ==================================================================== shifts

const SHIFT_JSON: &str = "SELECT to_jsonb(s) || jsonb_build_object('thoi_gian_bat_dau', s.bat_dau, 'thoi_gian_ket_thuc', s.ket_thuc,
       'khu', to_jsonb(l), 'khu_ten', l.ten,
       'members', (SELECT COALESCE(jsonb_agg(jsonb_build_object('id', e.id, 'ma_nv', e.ma_nv, 'ten', e.ten) ORDER BY e.ten), '[]')
                   FROM shift_members m JOIN employees e ON e.id = m.employee_id WHERE m.shift_id = s.id))
     FROM shifts s JOIN locations l ON l.id = s.khu_id";

async fn shift_json(pool: &PgPool, filter: &str, id: i64) -> AppResult<Value> {
    // `filter` is one of the fixed WHERE clauses below, never user input
    Ok(sqlx::query_scalar(&format!("{SHIFT_JSON} WHERE {filter}")).bind(id).fetch_optional(pool).await?.unwrap_or(Value::Null))
}

/// The open shift the current user works in.
pub async fn current_shift(pool: &PgPool, user: &CurrentUser) -> AppResult<Value> {
    let Some(emp) = user.employee_id else { return Ok(Value::Null) };
    shift_json(pool, "s.id = (SELECT m.shift_id FROM shift_members m JOIN shifts x ON x.id = m.shift_id WHERE m.employee_id = $1 AND NOT x.da_chot LIMIT 1)", emp).await
}

/// The open shift of an area (Theo khu).
pub async fn area_shift(pool: &PgPool, khu_id: i64) -> AppResult<Value> {
    shift_json(pool, "s.khu_id = $1 AND NOT s.da_chot", khu_id).await
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct ShiftQuery {
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub khu_id: Option<i64>,
}

/// Shifts by day (newest first, max 300).
pub async fn shift_list(pool: &PgPool, q: ShiftQuery) -> AppResult<Value> {
    let from = q.from.unwrap_or_else(|| today() - chrono::Duration::days(6));
    let to = q.to.unwrap_or_else(today);
    let rows: Vec<Value> = sqlx::query_scalar(&format!(
        "{SHIFT_JSON} WHERE s.ngay BETWEEN $1 AND $2 AND ($3::bigint IS NULL OR s.khu_id = $3) ORDER BY s.ngay DESC, s.bat_dau DESC LIMIT 300"
    ))
    .bind(from)
    .bind(to)
    .bind(q.khu_id)
    .fetch_all(pool)
    .await?;
    Ok(Value::Array(rows))
}

#[derive(Deserialize)]
pub struct OpenShift {
    pub khu_id: i64,
    /// Employees of the shift, chosen by a manager (Theo khu). Empty: the user opens their own shift.
    #[serde(default)]
    pub employee_ids: Vec<i64>,
    #[serde(default)]
    pub items: Vec<ItemInput>,
    #[serde(default)]
    pub request_id: Option<Uuid>,
}

/// Checks that each employee is active and not working in another open shift (call under the shift lock).
async fn check_free(conn: &mut PgConnection, employees: &[i64], except_shift: Option<i64>, me: Option<i64>) -> AppResult<()> {
    if employees.is_empty() {
        return Err(validation("Chọn ít nhất một nhân viên cho ca"));
    }
    for &e in employees {
        let r: Option<(String, bool)> = sqlx::query_as("SELECT ten, dang_hoat_dong FROM employees WHERE id = $1").bind(e).fetch_optional(&mut *conn).await?;
        let (ten, active) = r.ok_or_else(|| validation(format!("Không tìm thấy nhân viên #{e}")))?;
        if !active {
            return Err(validation(format!("{ten} đã ngưng làm việc")));
        }
        if let Some(other) = open_shift_of_employee(conn, e).await? {
            if Some(other.id) != except_shift {
                let khu: String = sqlx::query_scalar("SELECT ten FROM locations WHERE id = $1").bind(other.khu_id).fetch_one(&mut *conn).await?;
                return Err(AppError::Conflict(if Some(e) == me {
                    "Bạn đang có ca chưa kết".into()
                } else {
                    format!("{ten} đang có ca chưa kết tại {khu}")
                }));
            }
        }
    }
    Ok(())
}

async fn lock_shifts(conn: &mut PgConnection) -> AppResult<()> {
    // serialise shift changes so the "one open shift" checks are race-free and give friendly messages
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('wms.shift.open', 0))").execute(&mut *conn).await?;
    Ok(())
}

pub async fn open_shift(pool: &PgPool, user: &CurrentUser, req: OpenShift) -> AppResult<Value> {
    let mut members: Vec<i64> = Vec::new();
    if req.employee_ids.is_empty() {
        user.require("ca.cua_toi")?;
        members.push(user.employee_id.ok_or_else(|| validation("Tài khoản chưa gắn với nhân viên"))?);
    } else {
        user.require("ca.chot_khac")?;
        for e in &req.employee_ids {
            if !members.contains(e) {
                members.push(*e);
            }
        }
    }
    let mut tx = pool.begin().await?;
    lock_shifts(&mut tx).await?;
    check_free(&mut tx, &members, None, user.employee_id).await?;
    let khu = load_loc(&mut tx, req.khu_id, "khu").await?;
    if khu.loai != "KHU_LAU" || !khu.dang_hoat_dong {
        return Err(validation("Vui lòng chọn khu/lầu hợp lệ"));
    }
    if let Some(other) = open_shift_of_khu(&mut tx, khu.id).await? {
        let ten: String = sqlx::query_scalar("SELECT ten FROM employees WHERE id = $1").bind(other.employee_id).fetch_one(&mut *tx).await?;
        return Err(AppError::Conflict(format!("{} đang có ca của {ten}", khu.ten)));
    }
    let ngay = today();
    let shift_id: i64 = sqlx::query_scalar("INSERT INTO shifts (employee_id, khu_id, ngay) VALUES ($1,$2,$3) RETURNING id")
        .bind(members[0])
        .bind(khu.id)
        .bind(ngay)
        .fetch_one(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO shift_members (shift_id, employee_id) SELECT $1, unnest($2::bigint[])").bind(shift_id).bind(&members).execute(&mut *tx).await?;
    let mut voucher = Value::Null;
    if !req.items.is_empty() {
        let kho = kho_tong_id(&mut tx).await?;
        let v = VoucherInput {
            loai_phieu: "XUAT_KHO_TONG_SANG_KHU".into(),
            tu_vi_tri: Some(kho),
            den_vi_tri: Some(khu.id),
            employee_id: Some(members[0]),
            shift_id: Some(shift_id),
            ghi_chu: Some("Nhận hàng đầu ca".into()),
            items: req.items,
            request_id: req.request_id,
            ngay: None,
        };
        voucher = post_tx(&mut tx, user, &v, true).await?.json();
    }
    crate::audit::log(&mut tx, Some(user.id), "OPEN_SHIFT", "shift", Some(shift_id.to_string()), json!({"khu_id": khu.id, "members": members})).await?;
    tx.commit().await?;
    Ok(json!({"shift_id": shift_id, "voucher": voucher}))
}

#[derive(Deserialize)]
pub struct ShiftMembers {
    pub shift_id: i64,
    pub employee_ids: Vec<i64>,
}

/// Replaces the employees of an open shift (staff rotating during the day/week).
pub async fn set_shift_members(pool: &PgPool, user: &CurrentUser, req: ShiftMembers) -> AppResult<Value> {
    user.require("ca.chot_khac")?;
    let mut members: Vec<i64> = Vec::new();
    for e in &req.employee_ids {
        if !members.contains(e) {
            members.push(*e);
        }
    }
    let mut tx = pool.begin().await?;
    lock_shifts(&mut tx).await?;
    let s = shift_by_id(&mut tx, req.shift_id).await?.ok_or_else(|| AppError::NotFound("Ca".into()))?;
    if s.da_chot {
        return Err(AppError::Conflict("Ca này đã được chốt".into()));
    }
    check_free(&mut tx, &members, Some(s.id), None).await?;
    sqlx::query("DELETE FROM shift_members WHERE shift_id = $1").bind(s.id).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO shift_members (shift_id, employee_id) SELECT $1, unnest($2::bigint[])").bind(s.id).bind(&members).execute(&mut *tx).await?;
    if !members.contains(&s.employee_id) {
        sqlx::query("UPDATE shifts SET employee_id = $2 WHERE id = $1").bind(s.id).bind(members[0]).execute(&mut *tx).await?;
    }
    crate::audit::log(&mut tx, Some(user.id), "SHIFT_MEMBERS", "shift", Some(s.id.to_string()), json!({"members": members})).await?;
    tx.commit().await?;
    area_shift(pool, s.khu_id).await
}

#[derive(Deserialize)]
pub struct CountInput {
    pub product_id: i64,
    pub so_luong_thuc_te: Value,
}

struct Reconciled {
    product_id: i64,
    he_thong: Decimal,
    thuc_te: Decimal,
}

impl Reconciled {
    fn chenh(&self) -> Decimal {
        self.thuc_te - self.he_thong
    }
    fn json(&self) -> Value {
        let c = self.chenh();
        json!({
            "product_id": self.product_id, "he_thong": num(self.he_thong), "thuc_te": num(self.thuc_te),
            "chenh_lech": num(c), "that_thoat": num((-c).max(Decimal::ZERO)), "thua": num(c.max(Decimal::ZERO)),
        })
    }
}

fn parse_counts(counts: &[CountInput]) -> AppResult<BTreeMap<i64, Decimal>> {
    let mut m = BTreeMap::new();
    for c in counts {
        let q = parse_qty(&c.so_luong_thuc_te)?;
        if q < Decimal::ZERO {
            return Err(validation("Số đếm thực tế phải ≥ 0"));
        }
        m.insert(c.product_id, q);
    }
    Ok(m)
}

async fn balances_at(conn: &mut PgConnection, location_id: i64) -> AppResult<BTreeMap<i64, Decimal>> {
    let rows: Vec<(i64, Decimal)> = sqlx::query_as("SELECT product_id, so_luong FROM stock_balances WHERE location_id = $1")
        .bind(location_id)
        .fetch_all(&mut *conn)
        .await?;
    Ok(rows.into_iter().collect())
}

/// Turns count differences into vouchers: shortage → THAT_THOAT owed by `employee`,
/// surplus → DIEU_CHINH (separately for lines that were negative), then records the counts.
#[allow(clippy::too_many_arguments)]
async fn settle_counts(
    conn: &mut PgConnection,
    user: &CurrentUser,
    location_id: i64,
    employee_id: Option<i64>,
    shift_id: Option<i64>,
    ngay: NaiveDate,
    rows: &[Reconciled],
    context: &str,
) -> AppResult<Vec<Posted>> {
    let item = |p: i64, q: Decimal| ItemInput { product_id: p, so_luong: json!(q.to_string()) };
    let groups: [(&str, String, Vec<ItemInput>); 3] = [
        (
            "THAT_THOAT",
            format!("{context}: thiếu so với tồn lý thuyết"),
            rows.iter().filter(|r| r.chenh() < Decimal::ZERO).map(|r| item(r.product_id, -r.chenh())).collect(),
        ),
        (
            "DIEU_CHINH",
            format!("{context}: thừa so với tồn lý thuyết"),
            rows.iter().filter(|r| r.chenh() > Decimal::ZERO && r.he_thong >= Decimal::ZERO).map(|r| item(r.product_id, r.chenh())).collect(),
        ),
        (
            "DIEU_CHINH",
            format!("{context}: bù phần bán/chuyển vượt tồn (tồn hệ thống bị âm)"),
            rows.iter().filter(|r| r.chenh() > Decimal::ZERO && r.he_thong < Decimal::ZERO).map(|r| item(r.product_id, r.chenh())).collect(),
        ),
    ];
    let mut posted = Vec::new();
    for (loai, note, items) in groups {
        if items.is_empty() {
            continue;
        }
        let shortage = loai == "THAT_THOAT";
        let v = VoucherInput {
            loai_phieu: loai.into(),
            tu_vi_tri: shortage.then_some(location_id),
            den_vi_tri: (!shortage).then_some(location_id),
            employee_id,
            shift_id,
            ghi_chu: Some(note),
            items,
            request_id: None,
            ngay: None,
        };
        posted.push(post_tx(conn, user, &v, true).await?);
    }
    for r in rows {
        let so_phieu = posted.iter().find(|p| p.lines.iter().any(|(id, _)| *id == r.product_id)).map(|p| p.so_phieu.clone());
        sqlx::query(
            "INSERT INTO stock_counts (ngay, product_id, location_id, so_luong_he_thong, so_luong_thuc_te, chenh_lech,
                                       employee_id, shift_id, so_phieu, created_by)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
        )
        .bind(ngay)
        .bind(r.product_id)
        .bind(location_id)
        .bind(r.he_thong)
        .bind(r.thuc_te)
        .bind(r.chenh())
        .bind(employee_id)
        .bind(shift_id)
        .bind(so_phieu)
        .bind(user.id)
        .execute(&mut *conn)
        .await?;
    }
    Ok(posted)
}

fn vouchers_json(posted: &[Posted]) -> Value {
    Value::Array(posted.iter().map(|p| json!({"so_phieu": p.so_phieu, "loai_phieu": p.loai_phieu})).collect())
}

/// Shift close: count what is left in the area (uncounted lines = as recorded, negatives = 0),
/// book the differences, return everything counted to the central warehouse and lock the shift.
pub async fn close_shift(pool: &PgPool, user: &CurrentUser, shift_id: i64, counts: &[CountInput]) -> AppResult<Value> {
    if !user.has("ca.cua_toi") && !user.has("ca.chot_khac") {
        return Err(AppError::Forbidden("ca.cua_toi".into()));
    }
    let mut tx = pool.begin().await?;
    let out = close_shift_tx(&mut tx, user, shift_id, counts).await?;
    tx.commit().await?;
    Ok(out)
}

pub async fn close_shift_tx(tx: &mut PgConnection, user: &CurrentUser, shift_id: i64, counts: &[CountInput]) -> AppResult<Value> {
    let counted = parse_counts(counts)?;
    let s = shift_by_id(&mut *tx, shift_id).await?.ok_or_else(|| AppError::NotFound("Ca".into()))?;
    if s.da_chot {
        return Err(AppError::Conflict("Ca này đã được chốt".into()));
    }
    if !user.has("ca.chot_khac") && !is_member(&mut *tx, s.id, user.employee_id).await? {
        return Err(AppError::Forbidden("Bạn chỉ được kết ca của chính mình".into()));
    }
    let bal = balances_at(&mut *tx, s.khu_id).await?;
    let mut rows: Vec<Reconciled> = bal
        .iter()
        .filter(|(p, q)| !q.is_zero() || counted.contains_key(p))
        .map(|(&p, &q)| Reconciled { product_id: p, he_thong: q, thuc_te: counted.get(&p).copied().unwrap_or(q.max(Decimal::ZERO)) })
        .collect();
    for (&p, &q) in &counted {
        if !bal.contains_key(&p) {
            rows.push(Reconciled { product_id: p, he_thong: Decimal::ZERO, thuc_te: q });
        }
    }
    let mut posted = settle_counts(&mut *tx, user, s.khu_id, Some(s.employee_id), Some(s.id), s.ngay, &rows, "Kết ca").await?;
    let back: Vec<ItemInput> = rows
        .iter()
        .filter(|r| r.thuc_te > Decimal::ZERO)
        .map(|r| ItemInput { product_id: r.product_id, so_luong: json!(r.thuc_te.to_string()) })
        .collect();
    if !back.is_empty() {
        let kho = kho_tong_id(&mut *tx).await?;
        let v = VoucherInput {
            loai_phieu: "TRA_VE_KHO_TONG".into(),
            tu_vi_tri: Some(s.khu_id),
            den_vi_tri: Some(kho),
            employee_id: Some(s.employee_id),
            shift_id: Some(s.id),
            ghi_chu: Some("Trả hàng tồn cuối ca".into()),
            items: back,
            request_id: None,
            ngay: None,
        };
        posted.push(post_tx(&mut *tx, user, &v, true).await?);
    }
    sqlx::query("UPDATE shifts SET da_chot = true, ket_thuc = now() WHERE id = $1").bind(s.id).execute(&mut *tx).await?;
    crate::audit::log(&mut *tx, Some(user.id), "CLOSE_SHIFT", "shift", Some(s.id.to_string()), json!({"vouchers": vouchers_json(&posted)})).await?;
    Ok(json!({"shift_id": s.id, "reconciled": rows.iter().map(Reconciled::json).collect::<Vec<_>>(), "vouchers": vouchers_json(&posted)}))
}

#[derive(Deserialize)]
pub struct StockCount {
    pub location_id: i64,
    #[serde(default)]
    pub employee_id: Option<i64>,
    pub items: Vec<CountInput>,
}

/// Stock count (kiểm kê) of the counted lines only; shortages in an area are owed by the area
/// (khu đền hàng), at the central warehouse by the chosen employee.
pub async fn stock_count(pool: &PgPool, user: &CurrentUser, req: StockCount) -> AppResult<Value> {
    user.require("kiemke")?;
    if req.items.is_empty() {
        return Err(validation("Chưa nhập số đếm nào"));
    }
    let counted = parse_counts(&req.items)?;
    let mut tx = pool.begin().await?;
    let loc = load_loc(&mut tx, req.location_id, "vị trí").await?;
    let shift = if loc.loai == "KHU_LAU" { open_shift_of_khu(&mut tx, loc.id).await? } else { None };
    // shortages in an area are owed by the area; at the central warehouse by a person
    let employee_id = req.employee_id.or(shift.map(|s| s.employee_id));
    if loc.loai != "KHU_LAU" && employee_id.is_none() {
        return Err(validation("Chọn nhân viên chịu trách nhiệm cho lần kiểm kê này"));
    }
    let bal = balances_at(&mut tx, loc.id).await?;
    let rows: Vec<Reconciled> = counted
        .iter()
        .map(|(&p, &q)| Reconciled { product_id: p, he_thong: bal.get(&p).copied().unwrap_or_default(), thuc_te: q })
        .collect();
    let ngay = shift.map(|s| s.ngay).unwrap_or_else(today);
    let posted = settle_counts(&mut tx, user, loc.id, employee_id, shift.map(|s| s.id), ngay, &rows, "Kiểm kê").await?;
    tx.commit().await?;
    Ok(json!({"reconciled": rows.iter().map(Reconciled::json).collect::<Vec<_>>(), "vouchers": vouchers_json(&posted)}))
}

// ==================================================================== compensation (đền hàng)

pub async fn compensation_list(pool: &PgPool, da_dong: bool) -> AppResult<Value> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(json_agg(t ORDER BY t.khu_ten NULLS LAST, t.ten_nv, t.ngay DESC, t.id), '[]') FROM (
           SELECT c.id, c.employee_id, c.location_id, c.ngay, c.product_id, c.so_luong, c.so_tien, c.noi_dung, c.da_dong, c.dong_luc,
                  c.created_at AS thoi_gian_tao, e.ma_nv, e.ten AS ten_nv, k.ten AS khu_ten, p.ten_hang, p.don_vi_tinh,
                  v.so_phieu, l.ten AS location_ten,
                  -- who worked in that area that day, so the manager knows whom to collect from
                  (SELECT string_agg(DISTINCT se.ten, ', ') FROM shifts s JOIN shift_members sm ON sm.shift_id = s.id
                     JOIN employees se ON se.id = sm.employee_id WHERE s.khu_id = c.location_id AND s.ngay = c.ngay) AS nhan_vien_ca
           FROM compensations c
           LEFT JOIN employees e ON e.id = c.employee_id
           LEFT JOIN locations k ON k.id = c.location_id
           LEFT JOIN products p ON p.id = c.product_id
           LEFT JOIN voucher_lines vl ON vl.id = c.voucher_line_id
           LEFT JOIN vouchers v ON v.id = vl.voucher_id
           LEFT JOIN locations l ON l.id = v.tu_vi_tri
           WHERE c.da_dong = $1) t",
    )
    .bind(da_dong)
    .fetch_one(pool)
    .await?)
}

fn money(v: &Value) -> AppResult<Option<Decimal>> {
    match v {
        Value::Null => Ok(None),
        _ => {
            let d = parse_qty(v)?.round_dp(0);
            if d < Decimal::ZERO {
                return Err(validation("Số tiền không hợp lệ"));
            }
            Ok(Some(d))
        }
    }
}

#[derive(Deserialize)]
pub struct CompensationAdd {
    #[serde(default)]
    pub employee_id: Option<i64>,
    /// An area (khu) owes it instead of one person.
    #[serde(default)]
    pub location_id: Option<i64>,
    pub noi_dung: String,
    #[serde(default)]
    pub so_tien: Value,
}

pub async fn compensation_add(pool: &PgPool, user: &CurrentUser, req: CompensationAdd) -> AppResult<Value> {
    let noi_dung = req.noi_dung.trim();
    if noi_dung.is_empty() || req.employee_id.is_none() == req.location_id.is_none() {
        return Err(validation("Chọn khu hoặc nhân viên đền và ghi nội dung"));
    }
    let id: i64 = sqlx::query_scalar("INSERT INTO compensations (employee_id, location_id, ngay, noi_dung, so_tien) VALUES ($1,$2,$3,$4,$5) RETURNING id")
        .bind(req.employee_id)
        .bind(req.location_id)
        .bind(today())
        .bind(noi_dung)
        .bind(money(&req.so_tien)?)
        .fetch_one(pool)
        .await?;
    crate::audit::log_pool(pool, Some(user.id), "CREATE", "compensation", Some(id.to_string()), json!({"employee_id": req.employee_id, "location_id": req.location_id})).await?;
    Ok(json!({"id": id}))
}

/// Present-but-null stays `Some(Value::Null)` (clears the amount); absent is `None`.
fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}

#[derive(Deserialize)]
pub struct CompensationUpdate {
    pub id: i64,
    #[serde(default, deserialize_with = "present")]
    pub so_tien: Option<Value>,
    #[serde(default)]
    pub noi_dung: Option<String>,
    #[serde(default)]
    pub da_dong: Option<bool>,
}

pub async fn compensation_update(pool: &PgPool, user: &CurrentUser, req: CompensationUpdate) -> AppResult<Value> {
    let mut tx = pool.begin().await?;
    let exists: Option<i64> = sqlx::query_scalar("SELECT id FROM compensations WHERE id = $1 FOR UPDATE").bind(req.id).fetch_optional(&mut *tx).await?;
    exists.ok_or_else(|| AppError::NotFound("Khoản đền".into()))?;
    if let Some(v) = &req.so_tien {
        sqlx::query("UPDATE compensations SET so_tien = $2 WHERE id = $1").bind(req.id).bind(money(v)?).execute(&mut *tx).await?;
    }
    if let Some(n) = &req.noi_dung {
        sqlx::query("UPDATE compensations SET noi_dung = $2 WHERE id = $1").bind(req.id).bind(n.trim()).execute(&mut *tx).await?;
    }
    if let Some(d) = req.da_dong {
        sqlx::query("UPDATE compensations SET da_dong = $2, dong_luc = CASE WHEN $2 THEN now() END WHERE id = $1")
            .bind(req.id)
            .bind(d)
            .execute(&mut *tx)
            .await?;
    }
    crate::audit::log(&mut tx, Some(user.id), "UPDATE", "compensation", Some(req.id.to_string()), json!({"so_tien": req.so_tien, "da_dong": req.da_dong})).await?;
    let row: Value = sqlx::query_scalar("SELECT to_jsonb(c) FROM compensations c WHERE id = $1").bind(req.id).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(row)
}

// ==================================================================== reads & reports

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct StockQuery {
    pub location_id: Option<i64>,
    pub include_zero: bool,
}

pub async fn stock(pool: &PgPool, q: StockQuery) -> AppResult<Value> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(json_agg(t ORDER BY t.loc_order, t.location_id, t.ten_hang), '[]') FROM (
           SELECT p.id AS product_id, p.ma_hang, p.ten_hang, p.don_vi_tinh, l.id AS location_id, l.ten AS location_ten,
                  COALESCE(b.so_luong, 0) AS so_luong_ton, (l.loai <> 'KHO_TONG')::int AS loc_order
           FROM locations l CROSS JOIN products p
           LEFT JOIN stock_balances b ON b.product_id = p.id AND b.location_id = l.id
           WHERE l.dang_hoat_dong AND p.dang_hoat_dong
             AND (l.id = $1 OR ($1::bigint IS NULL AND l.loai <> 'CHI_NHANH'))
             AND ($2 OR COALESCE(b.so_luong, 0) <> 0)) t",
    )
    .bind(q.location_id)
    .bind(q.include_zero)
    .fetch_one(pool)
    .await?)
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct MovementQuery {
    pub ngay: Option<NaiveDate>,
    pub location_id: Option<i64>,
    pub loai_phieu: Option<String>,
    pub shift_id: Option<i64>,
}

/// History lines (newest first, max 500). Without `lichsu.tat_ca` a user only sees
/// vouchers booked to their own employee.
pub async fn movements(pool: &PgPool, user: &CurrentUser, q: MovementQuery) -> AppResult<Value> {
    let only_emp: Option<i64> = if user.has("lichsu.tat_ca") { None } else { Some(user.employee_id.unwrap_or(-1)) };
    let loai = q.loai_phieu.filter(|s| !s.is_empty());
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(json_agg(t ORDER BY t.voucher_id DESC, t.id), '[]') FROM (
           SELECT vl.id, v.id AS voucher_id, v.so_phieu, v.ngay, vl.product_id, vl.so_luong, v.tu_vi_tri, v.den_vi_tri,
                  v.loai_phieu, v.employee_id, v.shift_id, v.ghi_chu, v.created_at AS thoi_gian_tao,
                  p.ten_hang, p.don_vi_tinh, lt.ten AS tu_ten, ld.ten AS den_ten, e.ten AS ten_nv
           FROM vouchers v
           JOIN voucher_lines vl ON vl.voucher_id = v.id
           JOIN products p ON p.id = vl.product_id
           LEFT JOIN locations lt ON lt.id = v.tu_vi_tri
           LEFT JOIN locations ld ON ld.id = v.den_vi_tri
           LEFT JOIN employees e ON e.id = v.employee_id
           WHERE ($1::date IS NULL OR v.ngay = $1)
             AND ($2::bigint IS NULL OR v.tu_vi_tri = $2 OR v.den_vi_tri = $2)
             AND ($3::text IS NULL OR v.loai_phieu = $3)
             AND ($4::bigint IS NULL OR v.shift_id = $4)
             AND ($5::bigint IS NULL OR v.employee_id = $5)
           ORDER BY v.id DESC, vl.id
           LIMIT 500) t",
    )
    .bind(q.ngay)
    .bind(q.location_id)
    .bind(loai)
    .bind(q.shift_id)
    .bind(only_emp)
    .fetch_one(pool)
    .await?)
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Range {
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub location_id: Option<i64>,
}

impl Range {
    fn bounds(&self) -> (NaiveDate, NaiveDate) {
        let from = self.from.unwrap_or_else(today);
        (from, self.to.unwrap_or(from))
    }
}

/// Quantities per day, voucher type and product.
pub async fn report_daily(pool: &PgPool, r: Range) -> AppResult<Value> {
    let (from, to) = r.bounds();
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(json_agg(t ORDER BY t.ngay DESC, t.ten_hang), '[]') FROM (
           SELECT v.ngay, v.loai_phieu, p.id AS product_id, p.ma_hang, p.ten_hang, p.don_vi_tinh, sum(vl.so_luong) AS so_luong
           FROM vouchers v JOIN voucher_lines vl ON vl.voucher_id = v.id JOIN products p ON p.id = vl.product_id
           WHERE v.ngay BETWEEN $1 AND $2 AND ($3::bigint IS NULL OR v.tu_vi_tri = $3 OR v.den_vi_tri = $3)
           GROUP BY v.ngay, v.loai_phieu, p.id) t",
    )
    .bind(from)
    .bind(to)
    .bind(r.location_id)
    .fetch_one(pool)
    .await?)
}

pub async fn report_losses(pool: &PgPool, r: Range) -> AppResult<Value> {
    let (from, to) = r.bounds();
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(json_agg(t ORDER BY t.ngay DESC, t.ten_nv, t.ten_hang), '[]') FROM (
           SELECT v.ngay, v.employee_id, e.ma_nv, e.ten AS ten_nv, v.tu_vi_tri AS location_id, l.ten AS location_ten,
                  p.id AS product_id, p.ma_hang, p.ten_hang, p.don_vi_tinh, sum(vl.so_luong) AS so_luong
           FROM vouchers v JOIN voucher_lines vl ON vl.voucher_id = v.id JOIN products p ON p.id = vl.product_id
           LEFT JOIN employees e ON e.id = v.employee_id LEFT JOIN locations l ON l.id = v.tu_vi_tri
           WHERE v.loai_phieu = 'THAT_THOAT' AND v.ngay BETWEEN $1 AND $2
           GROUP BY v.ngay, v.employee_id, e.ma_nv, e.ten, v.tu_vi_tri, l.ten, p.id) t",
    )
    .bind(from)
    .bind(to)
    .fetch_one(pool)
    .await?)
}

/// Reconciliation for one location:
/// Tồn đầu + Nhập − Xuất − Bán − Trả ± Luân chuyển − Thất thoát ± Điều chỉnh = Tồn lý thuyết,
/// next to the counts recorded in the period.
pub async fn report_reconcile(pool: &PgPool, r: Range) -> AppResult<Value> {
    let (from, to) = r.bounds();
    let loc = r.location_id.ok_or_else(|| validation("Chọn vị trí"))?;
    Ok(sqlx::query_scalar(
        "WITH m AS (
           SELECT vl.product_id, v.ngay, v.loai_phieu, vl.so_luong AS q, (v.den_vi_tri = $1) AS vao
           FROM vouchers v JOIN voucher_lines vl ON vl.voucher_id = v.id
           WHERE (v.tu_vi_tri = $1 OR v.den_vi_tri = $1) AND v.ngay <= $3
         ), a AS (
           SELECT product_id,
             sum(CASE WHEN ngay < $2 THEN CASE WHEN vao THEN q ELSE -q END ELSE 0 END) AS ton_dau,
             sum(CASE WHEN ngay >= $2 AND vao AND loai_phieu IN ('NHAP_KHO_TONG','XUAT_KHO_TONG_SANG_KHU','TRA_VE_KHO_TONG') THEN q ELSE 0 END) AS nhap,
             sum(CASE WHEN ngay >= $2 AND NOT vao AND loai_phieu = 'XUAT_KHO_TONG_SANG_KHU' THEN q ELSE 0 END) AS xuat,
             sum(CASE WHEN ngay >= $2 AND loai_phieu = 'BAN_RA' THEN q ELSE 0 END) AS ban,
             sum(CASE WHEN ngay >= $2 AND NOT vao AND loai_phieu = 'TRA_VE_KHO_TONG' THEN q ELSE 0 END) AS tra,
             sum(CASE WHEN ngay >= $2 AND vao AND loai_phieu = 'LUAN_CHUYEN' THEN q ELSE 0 END) AS luan_chuyen_vao,
             sum(CASE WHEN ngay >= $2 AND NOT vao AND loai_phieu = 'LUAN_CHUYEN' THEN q ELSE 0 END) AS luan_chuyen_ra,
             sum(CASE WHEN ngay >= $2 AND loai_phieu = 'THAT_THOAT' THEN q ELSE 0 END) AS that_thoat,
             sum(CASE WHEN ngay >= $2 AND loai_phieu = 'DIEU_CHINH' THEN CASE WHEN vao THEN q ELSE -q END ELSE 0 END) AS dieu_chinh,
             sum(CASE WHEN ngay >= $2 AND loai_phieu IN ('MUON_VAO','TRA_MUON','CHO_MUON','NHAN_TRA') THEN CASE WHEN vao THEN q ELSE -q END ELSE 0 END) AS muon_tra
           FROM m GROUP BY product_id
         ), k AS (
           SELECT product_id, sum(so_luong_he_thong) AS he_thong, sum(so_luong_thuc_te) AS thuc_te, sum(chenh_lech) AS chenh_lech
           FROM stock_counts WHERE location_id = $1 AND ngay BETWEEN $2 AND $3 GROUP BY product_id
         )
         SELECT COALESCE(json_agg(t ORDER BY t.ten_hang), '[]') FROM (
           SELECT p.id AS product_id, p.ma_hang, p.ten_hang, p.don_vi_tinh,
                  COALESCE(a.ton_dau,0) AS ton_dau, COALESCE(a.nhap,0) AS nhap, COALESCE(a.xuat,0) AS xuat,
                  COALESCE(a.ban,0) AS ban, COALESCE(a.tra,0) AS tra, COALESCE(a.luan_chuyen_vao,0) AS luan_chuyen_vao,
                  COALESCE(a.luan_chuyen_ra,0) AS luan_chuyen_ra, COALESCE(a.that_thoat,0) AS that_thoat,
                  COALESCE(a.dieu_chinh,0) AS dieu_chinh, COALESCE(a.muon_tra,0) AS muon_tra,
                  COALESCE(a.ton_dau + a.nhap - a.xuat - a.ban - a.tra + a.luan_chuyen_vao - a.luan_chuyen_ra - a.that_thoat + a.dieu_chinh + a.muon_tra, 0) AS ton_ly_thuyet,
                  CASE WHEN k.product_id IS NULL THEN NULL
                       ELSE json_build_object('he_thong', k.he_thong, 'thuc_te', k.thuc_te, 'chenh_lech', k.chenh_lech) END AS kiem_ke
           FROM products p LEFT JOIN a ON a.product_id = p.id LEFT JOIN k ON k.product_id = p.id
           WHERE k.product_id IS NOT NULL
              OR a.ton_dau <> 0 OR a.nhap <> 0 OR a.xuat <> 0 OR a.ban <> 0 OR a.tra <> 0 OR a.luan_chuyen_vao <> 0
              OR a.luan_chuyen_ra <> 0 OR a.that_thoat <> 0 OR a.dieu_chinh <> 0 OR a.muon_tra <> 0) t",
    )
    .bind(loc)
    .bind(from)
    .bind(to)
    .fetch_one(pool)
    .await?)
}

/// Ledger vs balances: every balance must equal the sum of its voucher lines.
pub async fn integrity(pool: &PgPool) -> AppResult<Value> {
    let rows: Value = sqlx::query_scalar(
        "WITH led AS (
           SELECT vl.product_id, x.loc, sum(x.sign * vl.so_luong) AS q
           FROM vouchers v JOIN voucher_lines vl ON vl.voucher_id = v.id
           CROSS JOIN LATERAL (VALUES (v.tu_vi_tri, -1), (v.den_vi_tri, 1)) AS x(loc, sign)
           WHERE x.loc IS NOT NULL GROUP BY vl.product_id, x.loc)
         SELECT COALESCE(json_agg(t), '[]') FROM (
           SELECT COALESCE(b.product_id, led.product_id) AS product_id, COALESCE(b.location_id, led.loc) AS location_id,
                  COALESCE(b.so_luong, 0) AS balance, COALESCE(led.q, 0) AS ledger
           FROM stock_balances b FULL JOIN led ON led.product_id = b.product_id AND led.loc = b.location_id
           WHERE COALESCE(b.so_luong, 0) <> COALESCE(led.q, 0)) t",
    )
    .fetch_one(pool)
    .await?;
    let ok = rows.as_array().map(|a| a.is_empty()).unwrap_or(false);
    Ok(json!({"ok": ok, "mismatches": rows}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn qty_parsing() {
        assert_eq!(parse_qty(&json!(2.5)).unwrap(), Decimal::new(25, 1));
        assert_eq!(parse_qty(&json!("1,25")).unwrap(), Decimal::new(125, 2));
        assert_eq!(parse_qty(&json!(0.12345)).unwrap(), Decimal::new(123, 3));
        assert!(parse_qty(&json!("abc")).is_err());
        assert!(parse_qty(&json!(null)).is_err());
    }
}
