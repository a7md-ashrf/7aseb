-- Cart-level negotiated offer. Product prices and tax snapshots stay intact;
-- the offer is allocated to lines so refunds cannot exceed what was paid.

ALTER TABLE sales
    ADD COLUMN offer_discount_minor INTEGER NOT NULL DEFAULT 0
    CHECK (offer_discount_minor >= 0);
ALTER TABLE sales ADD COLUMN offer_note TEXT NULL;
ALTER TABLE sales ADD COLUMN offered_by_user_id INTEGER NULL REFERENCES users(id);
ALTER TABLE sale_items
    ADD COLUMN offer_allocated_minor INTEGER NOT NULL DEFAULT 0
    CHECK (offer_allocated_minor >= 0);

DROP TRIGGER sales_immutable;
CREATE TRIGGER sales_immutable
BEFORE UPDATE ON sales
WHEN NEW.receipt_no IS NOT OLD.receipt_no
  OR NEW.shift_id IS NOT OLD.shift_id
  OR NEW.cashier_id IS NOT OLD.cashier_id
  OR NEW.subtotal_minor IS NOT OLD.subtotal_minor
  OR NEW.discount_total_minor IS NOT OLD.discount_total_minor
  OR NEW.tax_total_minor IS NOT OLD.tax_total_minor
  OR NEW.total_minor IS NOT OLD.total_minor
  OR NEW.payment_method IS NOT OLD.payment_method
  OR NEW.cash_received_minor IS NOT OLD.cash_received_minor
  OR NEW.change_minor IS NOT OLD.change_minor
  OR NEW.return_window_days IS NOT OLD.return_window_days
  OR NEW.return_deadline_at IS NOT OLD.return_deadline_at
  OR NEW.tax_rate_bps IS NOT OLD.tax_rate_bps
  OR NEW.tax_inclusive IS NOT OLD.tax_inclusive
  OR NEW.offer_discount_minor IS NOT OLD.offer_discount_minor
  OR NEW.offer_note IS NOT OLD.offer_note
  OR NEW.offered_by_user_id IS NOT OLD.offered_by_user_id
  OR NEW.created_at IS NOT OLD.created_at
BEGIN
    SELECT RAISE(ABORT, 'sales are append-only');
END;

DROP TRIGGER sale_items_immutable;
CREATE TRIGGER sale_items_immutable
BEFORE UPDATE ON sale_items
WHEN NEW.sale_id IS NOT OLD.sale_id
  OR NEW.original_product_id IS NOT OLD.original_product_id
  OR NEW.name_snapshot IS NOT OLD.name_snapshot
  OR NEW.sku_snapshot IS NOT OLD.sku_snapshot
  OR NEW.unit_snapshot IS NOT OLD.unit_snapshot
  OR NEW.unit_price_minor IS NOT OLD.unit_price_minor
  OR NEW.discount_minor IS NOT OLD.discount_minor
  OR NEW.quantity IS NOT OLD.quantity
  OR NEW.tax_minor IS NOT OLD.tax_minor
  OR NEW.final_amount_minor IS NOT OLD.final_amount_minor
  OR NEW.cost_snapshot_minor IS NOT OLD.cost_snapshot_minor
  OR NEW.offer_allocated_minor IS NOT OLD.offer_allocated_minor
  OR (NEW.product_id IS NOT OLD.product_id
      AND (NEW.product_id IS NOT NULL OR OLD.product_id IS NULL))
BEGIN
    SELECT RAISE(ABORT, 'sale items are append-only');
END;

DROP TRIGGER sale_items_refund_bounds;
CREATE TRIGGER sale_items_refund_bounds
BEFORE UPDATE ON sale_items
WHEN NEW.refunded_quantity > NEW.quantity
  OR NEW.refunded_amount_minor > NEW.final_amount_minor - NEW.offer_allocated_minor
BEGIN
    SELECT RAISE(ABORT, 'refund exceeds sale line');
END;

DROP TRIGGER return_items_bounds;
CREATE TRIGGER return_items_bounds
BEFORE INSERT ON return_items
WHEN NEW.quantity > (
        SELECT quantity - refunded_quantity FROM sale_items WHERE id = NEW.sale_item_id
     )
  OR NEW.refund_amount_minor > (
        SELECT final_amount_minor - offer_allocated_minor - refunded_amount_minor
        FROM sale_items WHERE id = NEW.sale_item_id
     )
BEGIN
    SELECT RAISE(ABORT, 'return exceeds remaining sale line');
END;
