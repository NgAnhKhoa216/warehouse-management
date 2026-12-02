-- v0.5: the shift is the warehouse's working day, opened and closed by hand by Quản trị / Thủ kho.
-- Area staff work in the area they are assigned to (employees.khu_id) and need no shift.
ALTER TABLE shifts ALTER COLUMN employee_id DROP NOT NULL;
ALTER TABLE shifts ADD COLUMN opened_by UUID REFERENCES users(id) ON DELETE SET NULL;
ALTER TABLE shifts ADD COLUMN closed_by UUID REFERENCES users(id) ON DELETE SET NULL;
-- the old per-area shifts end here (their goods stay in the area)
UPDATE shifts SET da_chot = true, ket_thuc = now() WHERE NOT da_chot;

UPDATE permissions SET description = 'Bán, nhận, chuyển, trả tại khu được phân (nhân viên khu)' WHERE code = 'ca.cua_toi';
UPDATE permissions SET description = 'Mở / kết ca làm việc của kho, phân nhân viên cho khu' WHERE code = 'ca.chot_khac';
UPDATE permissions SET description = 'Thao tác mọi khu (không giới hạn ở khu được phân)' WHERE code = 'phieu.ngoai_ca';
UPDATE permissions SET description = 'Quản lý đền hàng' WHERE code = 'denhang';
INSERT INTO permissions (code, module, description) VALUES ('danhmuc.xoa', 'danhmuc', 'Xoá danh mục chưa có phiếu')
ON CONFLICT DO NOTHING;
INSERT INTO role_permissions (role_id, permission_code)
SELECT r.id, 'danhmuc.xoa' FROM roles r WHERE r.code = 'ADMIN'
ON CONFLICT DO NOTHING;
