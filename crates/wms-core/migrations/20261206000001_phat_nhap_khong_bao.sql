-- Fines (phạt) owed by an area, e.g. returning goods it received without reporting them.
-- They stay on the area's warning banner until marked paid (da_dong).
ALTER TABLE compensations ADD COLUMN phat boolean NOT NULL DEFAULT false;
