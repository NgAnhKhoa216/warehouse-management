-- v0.2: the customer's "kho chi nhánh" model replaces the generic WMS documents.
--   * one central warehouse (KHO_TONG) feeding sales areas / floors (KHU_LAU)
--   * employees work shifts in one area; vouchers (phiếu) move stock and are never edited
--   * shift close and stock counts turn shortages into losses (thất thoát) owed by an employee
-- Users, roles, login history, audit logs, settings and backups are kept.

-- ---------------------------------------------------------------- drop the v0.1 domain
DROP VIEW IF EXISTS product_stock_summary;
DROP TABLE IF EXISTS
    inventory_count_items, inventory_counts,
    stock_adjustment_items, stock_adjustments,
    stock_transfer_items, stock_transfers,
    goods_issue_items, goods_issues,
    goods_receipt_items, goods_receipts,
    purchase_order_items, purchase_orders,
    inventory_transactions, inventory_balances, inventory_lots,
    products, product_categories, suppliers,
    warehouse_locations, warehouses
CASCADE;
DROP FUNCTION IF EXISTS inventory_transactions_immutable() CASCADE;
DELETE FROM document_sequences;
DELETE FROM application_settings WHERE key = 'inventory';

-- ---------------------------------------------------------------- master data
CREATE TABLE locations (
    id               BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    ten              TEXT NOT NULL CHECK (btrim(ten) <> ''),
    loai             TEXT NOT NULL CHECK (loai IN ('KHO_TONG', 'KHU_LAU')),
    cho_phep_ton_am  BOOLEAN NOT NULL DEFAULT FALSE,
    dang_hoat_dong   BOOLEAN NOT NULL DEFAULT TRUE,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX locations_ten_uq ON locations (lower(ten));
CREATE UNIQUE INDEX locations_one_kho_tong ON locations (loai) WHERE loai = 'KHO_TONG';
INSERT INTO locations (ten, loai) VALUES ('Kho tổng', 'KHO_TONG');

CREATE TABLE products (
    id              BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    ma_hang         TEXT NOT NULL CHECK (btrim(ma_hang) <> ''),
    ten_hang        TEXT NOT NULL CHECK (btrim(ten_hang) <> ''),
    don_vi_tinh     TEXT NOT NULL DEFAULT 'cái',
    dang_hoat_dong  BOOLEAN NOT NULL DEFAULT TRUE,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX products_ma_hang_uq ON products (lower(ma_hang));

CREATE TABLE employees (
    id              BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    ma_nv           TEXT NOT NULL CHECK (btrim(ma_nv) <> ''),
    ten             TEXT NOT NULL CHECK (btrim(ten) <> ''),
    dang_hoat_dong  BOOLEAN NOT NULL DEFAULT TRUE,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX employees_ma_nv_uq ON employees (lower(ma_nv));

ALTER TABLE users ADD COLUMN employee_id BIGINT UNIQUE REFERENCES employees(id);

-- ---------------------------------------------------------------- shifts
CREATE TABLE shifts (
    id           BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    employee_id  BIGINT NOT NULL REFERENCES employees(id),
    khu_id       BIGINT NOT NULL REFERENCES locations(id),
    ngay         DATE NOT NULL,
    bat_dau      TIMESTAMPTZ NOT NULL DEFAULT now(),
    ket_thuc     TIMESTAMPTZ,
    da_chot      BOOLEAN NOT NULL DEFAULT FALSE,
    CHECK (da_chot = (ket_thuc IS NOT NULL))
);
-- one open shift per employee and per area
CREATE UNIQUE INDEX shifts_open_employee_uq ON shifts (employee_id) WHERE NOT da_chot;
CREATE UNIQUE INDEX shifts_open_khu_uq ON shifts (khu_id) WHERE NOT da_chot;
CREATE INDEX shifts_ngay_idx ON shifts (ngay DESC);

-- ---------------------------------------------------------------- vouchers (append-only)
CREATE TABLE vouchers (
    id           BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    so_phieu     TEXT NOT NULL UNIQUE,
    loai_phieu   TEXT NOT NULL CHECK (loai_phieu IN ('NHAP_KHO_TONG','XUAT_KHO_TONG_SANG_KHU','LUAN_CHUYEN',
                                                    'BAN_RA','TRA_VE_KHO_TONG','THAT_THOAT','DIEU_CHINH')),
    ngay         DATE NOT NULL,
    tu_vi_tri    BIGINT REFERENCES locations(id),
    den_vi_tri   BIGINT REFERENCES locations(id),
    employee_id  BIGINT REFERENCES employees(id),
    shift_id     BIGINT REFERENCES shifts(id),
    ghi_chu      TEXT,
    request_id   UUID UNIQUE,
    created_by   UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (tu_vi_tri IS NOT NULL OR den_vi_tri IS NOT NULL),
    CHECK (tu_vi_tri IS DISTINCT FROM den_vi_tri)
);
CREATE INDEX vouchers_ngay_idx ON vouchers (ngay DESC, id DESC);
CREATE INDEX vouchers_shift_idx ON vouchers (shift_id);
CREATE INDEX vouchers_tu_idx ON vouchers (tu_vi_tri, ngay);
CREATE INDEX vouchers_den_idx ON vouchers (den_vi_tri, ngay);

CREATE TABLE voucher_lines (
    id          BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    voucher_id  BIGINT NOT NULL REFERENCES vouchers(id),
    product_id  BIGINT NOT NULL REFERENCES products(id),
    so_luong    NUMERIC(18,3) NOT NULL CHECK (so_luong > 0),
    UNIQUE (voucher_id, product_id)
);
CREATE INDEX voucher_lines_product_idx ON voucher_lines (product_id);

CREATE FUNCTION forbid_voucher_change() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'Phiếu đã ghi không sửa/xoá được (%)', TG_TABLE_NAME USING ERRCODE = 'check_violation';
END $$;
CREATE TRIGGER vouchers_append_only BEFORE UPDATE OR DELETE ON vouchers
    FOR EACH ROW EXECUTE FUNCTION forbid_voucher_change();
CREATE TRIGGER voucher_lines_append_only BEFORE UPDATE OR DELETE ON voucher_lines
    FOR EACH ROW EXECUTE FUNCTION forbid_voucher_change();

-- Current stock per product and location. Only changed by the Rust posting code,
-- always together with a voucher line; may be negative where the rules allow it.
CREATE TABLE stock_balances (
    product_id   BIGINT NOT NULL REFERENCES products(id),
    location_id  BIGINT NOT NULL REFERENCES locations(id),
    so_luong     NUMERIC(18,3) NOT NULL DEFAULT 0,
    PRIMARY KEY (product_id, location_id)
);

-- ---------------------------------------------------------------- counts & compensation
CREATE TABLE stock_counts (
    id                 BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    ngay               DATE NOT NULL,
    product_id         BIGINT NOT NULL REFERENCES products(id),
    location_id        BIGINT NOT NULL REFERENCES locations(id),
    so_luong_he_thong  NUMERIC(18,3) NOT NULL,
    so_luong_thuc_te   NUMERIC(18,3) NOT NULL CHECK (so_luong_thuc_te >= 0),
    chenh_lech         NUMERIC(18,3) NOT NULL,
    employee_id        BIGINT REFERENCES employees(id),
    shift_id           BIGINT REFERENCES shifts(id),
    so_phieu           TEXT,
    created_by         UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at         TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX stock_counts_loc_idx ON stock_counts (location_id, ngay);

-- "Nhân viên đền hàng": one row per lost product line, or a manual entry.
CREATE TABLE compensations (
    id               BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    employee_id      BIGINT NOT NULL REFERENCES employees(id),
    ngay             DATE NOT NULL,
    voucher_line_id  BIGINT REFERENCES voucher_lines(id),
    product_id       BIGINT REFERENCES products(id),
    so_luong         NUMERIC(18,3),
    so_tien          NUMERIC(18,0) CHECK (so_tien >= 0),
    noi_dung         TEXT,
    da_dong          BOOLEAN NOT NULL DEFAULT FALSE,
    dong_luc         TIMESTAMPTZ,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (voucher_line_id IS NOT NULL OR btrim(coalesce(noi_dung, '')) <> '')
);
CREATE INDEX compensations_open_idx ON compensations (da_dong, employee_id);

-- ---------------------------------------------------------------- roles & permissions
DELETE FROM role_permissions;
DELETE FROM permissions;
INSERT INTO permissions (code, module, description) VALUES
 ('phieu.NHAP_KHO_TONG',          'phieu',    'Nhập kho tổng từ nhà cung cấp'),
 ('phieu.XUAT_KHO_TONG_SANG_KHU', 'phieu',    'Xuất kho tổng sang khu'),
 ('phieu.LUAN_CHUYEN',            'phieu',    'Luân chuyển giữa các khu'),
 ('phieu.BAN_RA',                 'phieu',    'Ghi bán'),
 ('phieu.TRA_VE_KHO_TONG',        'phieu',    'Trả hàng về kho tổng'),
 ('phieu.THAT_THOAT',             'phieu',    'Ghi thất thoát'),
 ('phieu.DIEU_CHINH',             'phieu',    'Điều chỉnh tồn'),
 ('phieu.ngoai_ca',               'phieu',    'Thao tác mọi khu, không cần mở ca'),
 ('ca.cua_toi',                   'ca',       'Mở / kết ca của chính mình'),
 ('ca.chot_khac',                 'ca',       'Kết ca của nhân viên khác'),
 ('kho.van_hanh',                 'kho',      'Kho tổng, theo khu, luân chuyển'),
 ('kiemke',                       'kho',      'Kiểm kê'),
 ('denhang',                      'kho',      'Quản lý nhân viên đền hàng'),
 ('baocao.xem',                   'baocao',   'Xem báo cáo'),
 ('baocao.that_thoat',            'baocao',   'Báo cáo thất thoát'),
 ('lichsu.tat_ca',                'lichsu',   'Xem lịch sử phiếu của mọi nhân viên'),
 ('danhmuc.xem',                  'danhmuc',  'Xem danh mục'),
 ('danhmuc.sua',                  'danhmuc',  'Thêm / sửa danh mục, tài khoản'),
 ('he_thong',                     'he_thong', 'Sao lưu, khôi phục, cài đặt, nhật ký');

INSERT INTO roles (code, name, description, is_system) VALUES
 ('THU_KHO',   'Thủ kho tổng', 'Nhập, xuất, kiểm kê kho tổng',     TRUE),
 ('QUAN_LY',   'Quản lý',      'Báo cáo, thất thoát, điều chỉnh',  TRUE),
 ('NHAN_VIEN', 'Nhân viên ca', 'Mở ca, bán, nhận, chuyển, trả',    TRUE)
ON CONFLICT (code) DO NOTHING;
UPDATE roles SET name = 'Quản trị', description = 'Toàn quyền, danh mục' WHERE code = 'ADMIN';

-- users of the v0.1 roles keep working under the closest new role
UPDATE user_roles ur SET role_id = (SELECT id FROM roles WHERE code = 'QUAN_LY')
 WHERE ur.role_id IN (SELECT id FROM roles WHERE code IN ('MANAGER', 'CONTROLLER', 'VIEWER'));
UPDATE user_roles ur SET role_id = (SELECT id FROM roles WHERE code = 'NHAN_VIEN')
 WHERE ur.role_id IN (SELECT id FROM roles WHERE code = 'STAFF');
DELETE FROM user_roles a USING user_roles b
 WHERE a.user_id = b.user_id AND a.role_id > b.role_id;
DELETE FROM roles WHERE code IN ('MANAGER', 'STAFF', 'CONTROLLER', 'VIEWER');

INSERT INTO role_permissions (role_id, permission_code)
SELECT r.id, p.code FROM roles r CROSS JOIN permissions p WHERE r.code = 'ADMIN';

INSERT INTO role_permissions (role_id, permission_code)
SELECT r.id, p.code FROM roles r JOIN permissions p ON p.code IN (
  'phieu.NHAP_KHO_TONG','phieu.XUAT_KHO_TONG_SANG_KHU','phieu.LUAN_CHUYEN','phieu.BAN_RA','phieu.TRA_VE_KHO_TONG',
  'phieu.ngoai_ca','kho.van_hanh','kiemke','denhang','baocao.xem','lichsu.tat_ca')
WHERE r.code = 'THU_KHO';

INSERT INTO role_permissions (role_id, permission_code)
SELECT r.id, p.code FROM roles r JOIN permissions p ON p.code IN (
  'phieu.XUAT_KHO_TONG_SANG_KHU','phieu.LUAN_CHUYEN','phieu.BAN_RA','phieu.TRA_VE_KHO_TONG','phieu.THAT_THOAT',
  'phieu.DIEU_CHINH','phieu.ngoai_ca','ca.chot_khac','kho.van_hanh','kiemke','denhang','baocao.xem',
  'baocao.that_thoat','lichsu.tat_ca','danhmuc.xem')
WHERE r.code = 'QUAN_LY';

INSERT INTO role_permissions (role_id, permission_code)
SELECT r.id, p.code FROM roles r JOIN permissions p ON p.code IN (
  'phieu.XUAT_KHO_TONG_SANG_KHU','phieu.LUAN_CHUYEN','phieu.BAN_RA','phieu.TRA_VE_KHO_TONG','ca.cua_toi')
WHERE r.code = 'NHAN_VIEN';
