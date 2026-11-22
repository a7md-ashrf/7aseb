-- Append-only hardening: returns, return_items and auth_events must never be
-- updated or deleted; sales immutability also covers the tax snapshot columns.

CREATE TRIGGER IF NOT EXISTS returns_no_update
BEFORE UPDATE ON returns
BEGIN
    SELECT RAISE(ABORT, 'returns are append-only');
END;

CREATE TRIGGER IF NOT EXISTS return_items_no_update
BEFORE UPDATE ON return_items
BEGIN
    SELECT RAISE(ABORT, 'return items are append-only');
END;

CREATE TRIGGER IF NOT EXISTS auth_events_no_update
BEFORE UPDATE ON auth_events
BEGIN
    SELECT RAISE(ABORT, 'auth events are append-only');
END;

CREATE TRIGGER IF NOT EXISTS auth_events_no_delete
BEFORE DELETE ON auth_events
BEGIN
    SELECT RAISE(ABORT, 'auth events are append-only');
END;

DROP TRIGGER IF EXISTS sales_immutable;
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
  OR NEW.created_at IS NOT OLD.created_at
BEGIN
    SELECT RAISE(ABORT, 'sales are append-only');
END;
