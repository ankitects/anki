ALTER TABLE revlog DROP COLUMN scheduler;
UPDATE col
SET ver = 18;