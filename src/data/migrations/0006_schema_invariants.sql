-- Schema invariant hardening (audit slice 2). Trigger-only: no table rebuilds,
-- existing rows untouched; future writes are guarded. `check_app_invariants`
-- surfaces pre-existing violations on restored/legacy databases.

-- ---------------------------------------------------------------------------
-- shifts: closed shifts must have an end time, sane time order, and recorded
-- expected cash; open shifts must not have an end time (already in 0005).
-- ---------------------------------------------------------------------------
CREATE TRIGGER IF NOT EXISTS shifts_closed_requires_end_insert
BEFORE INSERT ON shifts
WHEN NEW.is_open = 0 AND NEW.ended_at IS NULL
BEGIN
    SELECT RAISE(ABORT, 'invalid shift bounds');
END;

CREATE TRIGGER IF NOT EXISTS shifts_closed_requires_end_update
BEFORE UPDATE ON shifts
WHEN NEW.is_open = 0 AND NEW.ended_at IS NULL
BEGIN
    SELECT RAISE(ABORT, 'invalid shift bounds');
END;

CREATE TRIGGER IF NOT EXISTS shifts_end_after_start_insert
BEFORE INSERT ON shifts
WHEN NEW.ended_at IS NOT NULL AND NEW.ended_at < NEW.started_at
BEGIN
    SELECT RAISE(ABORT, 'invalid shift bounds');
END;

CREATE TRIGGER IF NOT EXISTS shifts_end_after_start_update
BEFORE UPDATE ON shifts
WHEN NEW.ended_at IS NOT NULL AND NEW.ended_at < NEW.started_at
BEGIN
    SELECT RAISE(ABORT, 'invalid shift bounds');
END;

CREATE TRIGGER IF NOT EXISTS shifts_closed_requires_expected_insert
BEFORE INSERT ON shifts
WHEN NEW.is_open = 0 AND NEW.expected_cash_minor IS NULL
BEGIN
    SELECT RAISE(ABORT, 'invalid shift bounds');
END;

CREATE TRIGGER IF NOT EXISTS shifts_closed_requires_expected_update
BEFORE UPDATE ON shifts
WHEN NEW.is_open = 0 AND NEW.expected_cash_minor IS NULL
BEGIN
    SELECT RAISE(ABORT, 'invalid shift bounds');
END;

-- ---------------------------------------------------------------------------
-- products / categories: no hard deletes (append-only catalog).
-- ---------------------------------------------------------------------------
CREATE TRIGGER IF NOT EXISTS products_no_delete
BEFORE DELETE ON products
BEGIN
    SELECT RAISE(ABORT, 'product delete forbidden');
END;

CREATE TRIGGER IF NOT EXISTS categories_no_delete
BEFORE DELETE ON categories
BEGIN
    SELECT RAISE(ABORT, 'category delete forbidden');
END;

-- ---------------------------------------------------------------------------
-- products: non-empty name.
-- ---------------------------------------------------------------------------
CREATE TRIGGER IF NOT EXISTS products_name_nonempty_insert
BEFORE INSERT ON products
WHEN length(trim(NEW.name)) = 0
BEGIN
    SELECT RAISE(ABORT, 'product name must not be empty');
END;

CREATE TRIGGER IF NOT EXISTS products_name_nonempty_update
BEFORE UPDATE OF name ON products
WHEN length(trim(NEW.name)) = 0
BEGIN
    SELECT RAISE(ABORT, 'product name must not be empty');
END;

-- ---------------------------------------------------------------------------
-- sale_items: refunds are non-decreasing (append-only refunds).
-- ---------------------------------------------------------------------------
CREATE TRIGGER IF NOT EXISTS sale_items_refunds_nondecreasing
BEFORE UPDATE ON sale_items
WHEN NEW.refunded_quantity < OLD.refunded_quantity
  OR NEW.refunded_amount_minor < OLD.refunded_amount_minor
BEGIN
    SELECT RAISE(ABORT, 'refunds must not decrease');
END;
