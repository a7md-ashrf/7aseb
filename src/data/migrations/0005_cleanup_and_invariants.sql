-- Post-audit cleanup and low-risk invariant hardening.
-- No table rebuilds: append-only triggers and FKs stay intact on restored DBs.

-- Single source of truth for lockout is `login_throttle`; the mirrored columns
-- on `users` are removed (they were never authoritative).
ALTER TABLE users DROP COLUMN failed_login_count;
ALTER TABLE users DROP COLUMN locked_until;

-- Dead role-era settings and the unused business-day switch.
DELETE FROM settings WHERE key IN (
    'require_receipt_for_cashier_return',
    'allow_cashier_returns',
    'refund_admin_threshold_minor',
    'manager_override_enabled',
    'business_day_mode'
);
DELETE FROM app_meta WHERE key = 'business_day_mode';

-- Refunded amounts may never exceed the original sale line.
CREATE TRIGGER IF NOT EXISTS sale_items_refund_bounds
BEFORE UPDATE ON sale_items
WHEN NEW.refunded_quantity > NEW.quantity
  OR NEW.refunded_amount_minor > NEW.final_amount_minor
BEGIN
    SELECT RAISE(ABORT, 'refund exceeds sale line');
END;

-- A new return line may never take more than the still-unrefunded quantity/amount.
CREATE TRIGGER IF NOT EXISTS return_items_bounds
BEFORE INSERT ON return_items
WHEN NEW.quantity > (
        SELECT quantity - refunded_quantity FROM sale_items WHERE id = NEW.sale_item_id
     )
  OR NEW.refund_amount_minor > (
        SELECT final_amount_minor - refunded_amount_minor
        FROM sale_items WHERE id = NEW.sale_item_id
     )
BEGIN
    SELECT RAISE(ABORT, 'return exceeds remaining sale line');
END;

-- Shift sanity. Existing rows are untouched; future writes are guarded.
CREATE TRIGGER IF NOT EXISTS shifts_bounds_insert
BEFORE INSERT ON shifts
WHEN NEW.opening_float_minor < 0
  OR (NEW.counted_cash_minor IS NOT NULL AND NEW.counted_cash_minor < 0)
  OR (NEW.is_open = 1 AND NEW.ended_at IS NOT NULL)
BEGIN
    SELECT RAISE(ABORT, 'invalid shift bounds');
END;

CREATE TRIGGER IF NOT EXISTS shifts_bounds_update
BEFORE UPDATE ON shifts
WHEN NEW.opening_float_minor < 0
  OR (NEW.counted_cash_minor IS NOT NULL AND NEW.counted_cash_minor < 0)
  OR (NEW.is_open = 1 AND NEW.ended_at IS NOT NULL)
BEGIN
    SELECT RAISE(ABORT, 'invalid shift bounds');
END;

-- Empty SKU/barcode values are meaningless (the app trims them to NULL).
CREATE TRIGGER IF NOT EXISTS products_nonempty_identity_insert
BEFORE INSERT ON products
WHEN NEW.sku = '' OR (NEW.barcode IS NOT NULL AND NEW.barcode = '')
BEGIN
    SELECT RAISE(ABORT, 'sku and barcode must not be empty');
END;

CREATE TRIGGER IF NOT EXISTS products_nonempty_identity_update
BEFORE UPDATE ON products
WHEN NEW.sku = '' OR (NEW.barcode IS NOT NULL AND NEW.barcode = '')
BEGIN
    SELECT RAISE(ABORT, 'sku and barcode must not be empty');
END;

-- Enforce the normalized category-name uniqueness the app already checks.
CREATE TRIGGER IF NOT EXISTS categories_normalized_unique_insert
BEFORE INSERT ON categories
WHEN EXISTS (SELECT 1 FROM categories WHERE normalized_name = NEW.normalized_name)
BEGIN
    SELECT RAISE(ABORT, 'category exists');
END;

CREATE TRIGGER IF NOT EXISTS categories_normalized_unique_update
BEFORE UPDATE OF normalized_name ON categories
WHEN EXISTS (
    SELECT 1 FROM categories
    WHERE normalized_name = NEW.normalized_name AND id <> NEW.id
)
BEGIN
    SELECT RAISE(ABORT, 'category exists');
END;

-- Receipt sequences and throttle counters are non-negative by construction.
CREATE TRIGGER IF NOT EXISTS receipt_counters_positive_insert
BEFORE INSERT ON receipt_counters
WHEN NEW.next_sequence < 1
BEGIN
    SELECT RAISE(ABORT, 'invalid receipt sequence');
END;

CREATE TRIGGER IF NOT EXISTS receipt_counters_positive_update
BEFORE UPDATE ON receipt_counters
WHEN NEW.next_sequence < 1
BEGIN
    SELECT RAISE(ABORT, 'invalid receipt sequence');
END;

CREATE TRIGGER IF NOT EXISTS login_throttle_nonnegative_insert
BEFORE INSERT ON login_throttle
WHEN NEW.failed_count < 0
BEGIN
    SELECT RAISE(ABORT, 'invalid throttle state');
END;

CREATE TRIGGER IF NOT EXISTS login_throttle_nonnegative_update
BEFORE UPDATE ON login_throttle
WHEN NEW.failed_count < 0
BEGIN
    SELECT RAISE(ABORT, 'invalid throttle state');
END;
