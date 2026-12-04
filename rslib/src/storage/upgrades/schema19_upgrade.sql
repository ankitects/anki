ALTER TABLE revlog
  ADD COLUMN scheduler text NOT NULL DEFAULT '';
UPDATE col
SET ver = 19;