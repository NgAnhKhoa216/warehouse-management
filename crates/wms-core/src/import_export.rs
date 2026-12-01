//! CSV / Excel import of products and CSV / Excel export of any list or report.

use std::collections::HashMap;
use std::path::Path;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::auth::CurrentUser;
use crate::error::{validation, AppError, AppResult};
use crate::master::{self, ProductInput};

#[derive(Deserialize, Clone)]
pub struct Column {
    pub key: String,
    pub header: String,
}

fn ext(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

fn cell_text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => if *b { "Yes".into() } else { "No".into() },
        other => other.to_string(),
    }
}

/// Writes rows (JSON objects) to .csv (UTF-8 with BOM so Excel shows Vietnamese correctly) or .xlsx.
pub fn write_rows(path: &Path, columns: &[Column], rows: &[Value]) -> AppResult<usize> {
    if columns.is_empty() {
        return Err(validation("No columns to export"));
    }
    match ext(path).as_str() {
        "csv" => {
            let mut bytes = vec![0xEF, 0xBB, 0xBF];
            {
                let mut w = csv::Writer::from_writer(&mut bytes);
                w.write_record(columns.iter().map(|c| c.header.as_str())).map_err(|e| AppError::Internal(e.to_string()))?;
                for r in rows {
                    w.write_record(columns.iter().map(|c| cell_text(&r[&c.key]))).map_err(|e| AppError::Internal(e.to_string()))?;
                }
                w.flush()?;
            }
            std::fs::write(path, bytes)?;
        }
        "xlsx" => {
            use rust_xlsxwriter::{Format, Workbook};
            let mut wb = Workbook::new();
            let ws = wb.add_worksheet();
            let bold = Format::new().set_bold();
            let xe = |e: rust_xlsxwriter::XlsxError| AppError::Internal(e.to_string());
            for (ci, c) in columns.iter().enumerate() {
                ws.write_string_with_format(0, ci as u16, &c.header, &bold).map_err(xe)?;
                ws.set_column_width(ci as u16, 16).map_err(xe)?;
            }
            for (ri, r) in rows.iter().enumerate() {
                for (ci, c) in columns.iter().enumerate() {
                    let row = ri as u32 + 1;
                    let col = ci as u16;
                    match &r[&c.key] {
                        Value::Number(n) => { ws.write_number(row, col, n.as_f64().unwrap_or_default()).map_err(xe)?; }
                        Value::Null => {}
                        v => { ws.write_string(row, col, cell_text(v)).map_err(xe)?; }
                    }
                }
            }
            ws.set_freeze_panes(1, 0).map_err(xe)?;
            wb.save(path).map_err(xe)?;
        }
        _ => return Err(validation("Export file must end in .csv or .xlsx")),
    }
    Ok(rows.len())
}

/// Reads a sheet into header->value maps (first row = headers, case-insensitive).
fn read_table(path: &Path) -> AppResult<Vec<HashMap<String, String>>> {
    let norm = |s: &str| s.trim().to_lowercase().replace([' ', '-'], "_");
    let mut out = Vec::new();
    match ext(path).as_str() {
        "csv" => {
            let raw = std::fs::read(path)?;
            let raw = raw.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(&raw);
            let mut r = csv::ReaderBuilder::new().flexible(true).from_reader(raw);
            let headers: Vec<String> = r.headers().map_err(|e| validation(e.to_string()))?.iter().map(norm).collect();
            for rec in r.records() {
                let rec = rec.map_err(|e| validation(e.to_string()))?;
                out.push(headers.iter().cloned().zip(rec.iter().map(|s| s.trim().to_string())).collect());
            }
        }
        "xlsx" | "xls" => {
            use calamine::{open_workbook_auto, Data, Reader};
            let mut wb = open_workbook_auto(path).map_err(|e| validation(format!("Cannot open workbook: {e}")))?;
            let sheet = wb.sheet_names().first().cloned().ok_or_else(|| validation("Workbook has no sheets"))?;
            let range = wb.worksheet_range(&sheet).map_err(|e| validation(e.to_string()))?;
            let mut rows = range.rows();
            let headers: Vec<String> = rows.next().map(|r| r.iter().map(|c| norm(&c.to_string())).collect()).unwrap_or_default();
            for row in rows {
                let vals = row.iter().map(|c| match c {
                    Data::Float(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", *f as i64),
                    other => other.to_string().trim().to_string(),
                });
                out.push(headers.iter().cloned().zip(vals).collect());
            }
        }
        _ => return Err(validation("Import file must be .csv or .xlsx")),
    }
    Ok(out)
}

#[derive(Serialize)]
pub struct ImportResult {
    pub total_rows: usize,
    pub created: usize,
    pub updated: usize,
    pub errors: Vec<ImportError>,
    pub dry_run: bool,
}

#[derive(Serialize)]
pub struct ImportError {
    pub row: usize,
    pub message: String,
}

pub const PRODUCT_COLUMNS: &[&str] = &[
    "sku", "barcode", "name", "description", "category_code", "uom", "cost_price", "selling_price", "min_stock", "max_stock",
    "track_lots", "track_expiry", "status",
];

fn dec(row: &HashMap<String, String>, k: &str) -> Result<Option<Decimal>, String> {
    match row.get(k).map(|s| s.trim()).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(s) => s.replace(',', "").parse::<Decimal>().map(Some).map_err(|_| format!("{k}: '{s}' is not a number")),
    }
}

fn flag(row: &HashMap<String, String>, k: &str) -> bool {
    matches!(row.get(k).map(|s| s.trim().to_lowercase()).as_deref(), Some("1" | "true" | "yes" | "y" | "x" | "có"))
}

/// Imports products, matching existing ones by SKU (update) or creating new ones.
/// All-or-nothing: if any row is invalid nothing is saved and every error is reported.
pub async fn import_products(pool: &PgPool, user: &CurrentUser, path: &Path, dry_run: bool) -> AppResult<ImportResult> {
    let rows = read_table(path)?;
    if rows.is_empty() {
        return Err(validation("The file has no data rows"));
    }
    if rows.len() > 50_000 {
        return Err(validation("At most 50,000 rows per import"));
    }
    let categories: HashMap<String, Uuid> = sqlx::query_as::<_, (String, Uuid)>("SELECT upper(code), id FROM product_categories")
        .fetch_all(pool).await?.into_iter().collect();
    let existing: HashMap<String, Uuid> = sqlx::query_as::<_, (String, Uuid)>("SELECT lower(sku), id FROM products")
        .fetch_all(pool).await?.into_iter().collect();

    let mut errors = Vec::new();
    let mut inputs = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (i, row) in rows.iter().enumerate() {
        let line = i + 2; // header is row 1
        let sku = row.get("sku").cloned().unwrap_or_default();
        if !seen.insert(sku.to_lowercase()) {
            errors.push(ImportError { row: line, message: format!("Duplicate SKU '{sku}' in file") });
            continue;
        }
        let parsed = (|| -> Result<ProductInput, String> {
            let category_id = match row.get("category_code").map(|s| s.trim().to_uppercase()).filter(|s| !s.is_empty()) {
                Some(c) => Some(*categories.get(&c).ok_or(format!("Unknown category code '{c}'"))?),
                None => None,
            };
            Ok(ProductInput {
                id: existing.get(&sku.trim().to_lowercase()).copied(),
                sku: sku.clone(),
                barcode: row.get("barcode").cloned(),
                name: row.get("name").cloned().unwrap_or_default(),
                description: row.get("description").cloned(),
                category_id,
                uom: row.get("uom").cloned(),
                cost_price: dec(row, "cost_price")?.unwrap_or_default(),
                selling_price: dec(row, "selling_price")?.unwrap_or_default(),
                min_stock: dec(row, "min_stock")?.unwrap_or_default(),
                max_stock: dec(row, "max_stock")?,
                default_location_id: None,
                track_lots: flag(row, "track_lots"),
                track_expiry: flag(row, "track_expiry"),
                status: row.get("status").cloned().filter(|s| !s.trim().is_empty()),
            })
        })();
        match parsed {
            Ok(p) => inputs.push((line, p)),
            Err(m) => errors.push(ImportError { row: line, message: m }),
        }
    }

    let mut created = 0;
    let mut updated = 0;
    let mut tx = pool.begin().await?;
    for (line, mut p) in inputs {
        // keep the existing default location on update
        if let Some(id) = p.id {
            p.default_location_id = sqlx::query_scalar("SELECT default_location_id FROM products WHERE id = $1").bind(id).fetch_one(&mut *tx).await?;
        }
        let is_update = p.id.is_some();
        sqlx::query("SAVEPOINT row_sp").execute(&mut *tx).await?;
        match master::save_product_tx(&mut tx, user, &p).await {
            Ok(_) => {
                sqlx::query("RELEASE SAVEPOINT row_sp").execute(&mut *tx).await?;
                if is_update { updated += 1 } else { created += 1 }
            }
            Err(e) => {
                sqlx::query("ROLLBACK TO SAVEPOINT row_sp").execute(&mut *tx).await?;
                errors.push(ImportError { row: line, message: e.to_string() });
            }
        }
    }
    errors.sort_by_key(|e| e.row);
    if dry_run || !errors.is_empty() {
        tx.rollback().await?;
        if !errors.is_empty() {
            created = 0;
            updated = 0;
        }
    } else {
        tx.commit().await?;
    }
    Ok(ImportResult { total_rows: rows.len(), created, updated, errors, dry_run })
}

/// Template file with the expected product columns.
pub fn write_product_template(path: &Path) -> AppResult<()> {
    let cols: Vec<Column> = PRODUCT_COLUMNS.iter().map(|c| Column { key: c.to_string(), header: c.to_string() }).collect();
    let sample = serde_json::json!({"sku": "SKU-001", "barcode": "8930000000001", "name": "Sample product", "description": "",
        "category_code": "", "uom": "PCS", "cost_price": 10000, "selling_price": 15000, "min_stock": 10, "max_stock": 100,
        "track_lots": "no", "track_expiry": "no", "status": "ACTIVE"});
    write_rows(path, &cols, &[sample])?;
    Ok(())
}
