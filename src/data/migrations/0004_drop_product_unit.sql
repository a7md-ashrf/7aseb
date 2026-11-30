-- Remove the unused product-level `unit` field. Sale receipts keep their own
-- `sale_items.unit_snapshot`, so historical sales remain intact.
ALTER TABLE products DROP COLUMN unit;
