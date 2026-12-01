-- v0.3: shifts with several employees, losses owed by the area (khu đền hàng),
-- borrowing / lending goods between branches (chi nhánh).

-- ---------------------------------------------------------------- shift members
-- shifts.employee_id stays the person who opened / leads the shift; every member
-- (including that person) is listed here. "One open shift per employee" is checked
-- in Rust under the shift advisory lock, because it spans two tables.
CREATE TABLE shift_members (
    shift_id     BIGINT NOT NULL REFERENCES shifts(id),
    employee_id  BIGINT NOT NULL REFERENCES employees(id),
    PRIMARY KEY (shift_id, employee_id)
);
CREATE INDEX shift_members_employee_idx ON shift_members (employee_id);
INSERT INTO shift_members (shift_id, employee_id) SELECT id, employee_id FROM shifts;
DROP INDEX shifts_open_employee_uq;

-- ---------------------------------------------------------------- other branches
ALTER TABLE locations DROP CONSTRAINT locations_loai_check;
ALTER TABLE locations ADD CONSTRAINT locations_loai_check CHECK (loai IN ('KHO_TONG', 'KHU_LAU', 'CHI_NHANH'));

ALTER TABLE vouchers DROP CONSTRAINT vouchers_loai_phieu_check;
ALTER TABLE vouchers ADD CONSTRAINT vouchers_loai_phieu_check CHECK (loai_phieu IN (
    'NHAP_KHO_TONG','XUAT_KHO_TONG_SANG_KHU','LUAN_CHUYEN','BAN_RA','TRA_VE_KHO_TONG','THAT_THOAT','DIEU_CHINH',
    'MUON_VAO','TRA_MUON','CHO_MUON','NHAN_TRA'));

-- ---------------------------------------------------------------- compensation owed by an area
ALTER TABLE compensations ALTER COLUMN employee_id DROP NOT NULL;
ALTER TABLE compensations ADD COLUMN location_id BIGINT REFERENCES locations(id);
UPDATE compensations c SET location_id = v.tu_vi_tri
FROM voucher_lines vl JOIN vouchers v ON v.id = vl.voucher_id JOIN locations l ON l.id = v.tu_vi_tri
WHERE vl.id = c.voucher_line_id AND l.loai = 'KHU_LAU';
ALTER TABLE compensations ADD CONSTRAINT compensations_owner_check CHECK (employee_id IS NOT NULL OR location_id IS NOT NULL);

-- ---------------------------------------------------------------- permissions
INSERT INTO permissions (code, module, description) VALUES
 ('phieu.MUON_VAO', 'phieu', 'Mượn hàng từ chi nhánh khác'),
 ('phieu.TRA_MUON', 'phieu', 'Trả hàng đã mượn cho chi nhánh khác'),
 ('phieu.CHO_MUON', 'phieu', 'Cho chi nhánh khác mượn hàng'),
 ('phieu.NHAN_TRA', 'phieu', 'Nhận lại hàng chi nhánh khác trả')
ON CONFLICT DO NOTHING;
UPDATE permissions SET description = 'Mở / kết ca hộ nhân viên, chọn nhân viên cho ca' WHERE code = 'ca.chot_khac';

INSERT INTO role_permissions (role_id, permission_code)
SELECT r.id, p.code FROM roles r JOIN permissions p ON p.code IN ('phieu.MUON_VAO','phieu.TRA_MUON','phieu.CHO_MUON','phieu.NHAN_TRA')
WHERE r.code IN ('ADMIN', 'THU_KHO', 'QUAN_LY')
ON CONFLICT DO NOTHING;
INSERT INTO role_permissions (role_id, permission_code)
SELECT r.id, 'ca.chot_khac' FROM roles r WHERE r.code = 'THU_KHO'
ON CONFLICT DO NOTHING;
