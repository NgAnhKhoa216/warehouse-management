-- Standing area assignment of an employee (staff rotate by day or week). The day's shift of that area
-- opens by itself when an assigned employee first logs in that day.
ALTER TABLE employees ADD COLUMN khu_id BIGINT REFERENCES locations(id);
UPDATE employees e SET khu_id = (
    SELECT s.khu_id FROM shift_members m JOIN shifts s ON s.id = m.shift_id
    WHERE m.employee_id = e.id ORDER BY s.bat_dau DESC LIMIT 1);
UPDATE permissions SET description = 'Làm ca (ca tự mở khi đăng nhập lần đầu trong ngày)' WHERE code = 'ca.cua_toi';
UPDATE permissions SET description = 'Phân khu cho nhân viên, kiểm kê và kết ca' WHERE code = 'ca.chot_khac';
