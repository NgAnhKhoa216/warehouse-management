-- An area's debt (đền hàng / phạt) is shared evenly by the staff assigned to the area when the
-- debt is booked. Their ids are kept on the row, since closing the shift clears the assignments.
ALTER TABLE compensations ADD COLUMN nhan_vien_ids bigint[];

CREATE FUNCTION compensations_area_staff() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.location_id IS NOT NULL AND NEW.nhan_vien_ids IS NULL THEN
    NEW.nhan_vien_ids := ARRAY(SELECT id FROM employees WHERE khu_id = NEW.location_id AND dang_hoat_dong ORDER BY id);
  END IF;
  RETURN NEW;
END $$;

CREATE TRIGGER compensations_area_staff BEFORE INSERT ON compensations
  FOR EACH ROW EXECUTE FUNCTION compensations_area_staff();

-- existing area debts: the staff assigned now
UPDATE compensations c SET nhan_vien_ids = ARRAY(SELECT id FROM employees e WHERE e.khu_id = c.location_id AND e.dang_hoat_dong ORDER BY id)
WHERE c.location_id IS NOT NULL;
