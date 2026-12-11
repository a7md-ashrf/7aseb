-- Unified POS treasury (cash/card/bank/wallet), split-funded purchases, and
-- shift cash snapshots. Append-only: no existing migration is edited.

ALTER TABLE shifts ADD COLUMN opening_cash_snapshot_minor INTEGER NOT NULL DEFAULT 0;

CREATE TRIGGER shifts_cash_snapshot_nonnegative_insert
BEFORE INSERT ON shifts
WHEN NEW.opening_cash_snapshot_minor < 0
BEGIN
    SELECT RAISE(ABORT, 'invalid shift bounds');
END;

CREATE TRIGGER shifts_cash_snapshot_nonnegative_update
BEFORE UPDATE ON shifts
WHEN NEW.opening_cash_snapshot_minor < 0
BEGIN
    SELECT RAISE(ABORT, 'invalid shift bounds');
END;

CREATE TABLE stock_purchases (
    id INTEGER PRIMARY KEY,
    total_cost_minor INTEGER NOT NULL CHECK (total_cost_minor > 0),
    supplier_reference TEXT NULL,
    note TEXT NULL,
    actor_id INTEGER NOT NULL REFERENCES users(id),
    shift_id INTEGER NULL REFERENCES shifts(id),
    key_id INTEGER NULL REFERENCES stock_authorization_keys(id),
    use_batch TEXT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX stock_purchases_created ON stock_purchases(created_at);
CREATE INDEX stock_purchases_shift ON stock_purchases(shift_id);
CREATE INDEX stock_purchases_key ON stock_purchases(key_id);

CREATE TABLE stock_purchase_lines (
    id INTEGER PRIMARY KEY,
    purchase_id INTEGER NOT NULL REFERENCES stock_purchases(id),
    product_id INTEGER NULL REFERENCES products(id) ON DELETE SET NULL,
    original_product_id INTEGER NOT NULL,
    product_name_snapshot TEXT NOT NULL,
    product_sku_snapshot TEXT NOT NULL,
    quantity INTEGER NOT NULL CHECK (quantity > 0),
    unit_cost_minor INTEGER NOT NULL CHECK (unit_cost_minor >= 0),
    total_cost_minor INTEGER NOT NULL CHECK (total_cost_minor >= 0),
    stock_movement_id INTEGER NOT NULL UNIQUE REFERENCES stock_movements(id)
);
CREATE INDEX stock_purchase_lines_purchase ON stock_purchase_lines(purchase_id);
CREATE INDEX stock_purchase_lines_product
    ON stock_purchase_lines(original_product_id, purchase_id);

CREATE TABLE treasury_accounts (
    method TEXT PRIMARY KEY CHECK (method IN ('cash','card','bank','wallet')),
    balance_minor INTEGER NOT NULL DEFAULT 0 CHECK (balance_minor >= 0),
    updated_at INTEGER NOT NULL
);
INSERT INTO treasury_accounts(method, balance_minor, updated_at) VALUES
    ('cash', 0, 0), ('card', 0, 0), ('bank', 0, 0), ('wallet', 0, 0);

CREATE TABLE treasury_ledger_entries (
    id INTEGER PRIMARY KEY,
    method TEXT NOT NULL CHECK (method IN ('cash','card','bank','wallet')),
    delta_minor INTEGER NOT NULL CHECK (delta_minor <> 0),
    balance_after_minor INTEGER NOT NULL CHECK (balance_after_minor >= 0),
    entry_type TEXT NOT NULL CHECK (entry_type IN (
        'initial','admin_deposit','admin_withdrawal','sale','refund',
        'debt_collection','stock_purchase'
    )),
    shift_id INTEGER NULL REFERENCES shifts(id),
    actor_id INTEGER NULL REFERENCES users(id),
    sale_id INTEGER NULL REFERENCES sales(id),
    return_id INTEGER NULL REFERENCES returns(id),
    debt_entry_id INTEGER NULL REFERENCES debt_ledger_entries(id),
    purchase_id INTEGER NULL REFERENCES stock_purchases(id),
    reason TEXT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX treasury_ledger_time ON treasury_ledger_entries(created_at);
CREATE INDEX treasury_ledger_shift ON treasury_ledger_entries(shift_id, method);
CREATE INDEX treasury_ledger_purchase ON treasury_ledger_entries(purchase_id);

CREATE TABLE stock_purchase_payments (
    id INTEGER PRIMARY KEY,
    purchase_id INTEGER NOT NULL REFERENCES stock_purchases(id),
    source_kind TEXT NOT NULL CHECK (source_kind IN ('pos_component','external')),
    method TEXT NOT NULL CHECK (method IN ('cash','card','bank','wallet')),
    amount_minor INTEGER NOT NULL CHECK (amount_minor > 0),
    treasury_entry_id INTEGER NULL UNIQUE REFERENCES treasury_ledger_entries(id),
    CHECK (
        (source_kind = 'pos_component' AND treasury_entry_id IS NOT NULL)
        OR (source_kind = 'external' AND treasury_entry_id IS NULL)
    )
);
CREATE INDEX stock_purchase_payments_purchase ON stock_purchase_payments(purchase_id);

CREATE TRIGGER treasury_ledger_no_update
BEFORE UPDATE ON treasury_ledger_entries BEGIN
    SELECT RAISE(ABORT, 'treasury ledger is append-only');
END;

CREATE TRIGGER treasury_ledger_no_delete
BEFORE DELETE ON treasury_ledger_entries BEGIN
    SELECT RAISE(ABORT, 'treasury ledger is append-only');
END;

CREATE TRIGGER stock_purchases_no_update
BEFORE UPDATE ON stock_purchases BEGIN
    SELECT RAISE(ABORT, 'stock purchases are append-only');
END;

CREATE TRIGGER stock_purchases_no_delete
BEFORE DELETE ON stock_purchases BEGIN
    SELECT RAISE(ABORT, 'stock purchases are append-only');
END;

CREATE TRIGGER stock_purchase_lines_no_update
BEFORE UPDATE ON stock_purchase_lines
WHEN NEW.purchase_id IS NOT OLD.purchase_id
  OR NEW.original_product_id IS NOT OLD.original_product_id
  OR NEW.product_name_snapshot IS NOT OLD.product_name_snapshot
  OR NEW.product_sku_snapshot IS NOT OLD.product_sku_snapshot
  OR NEW.quantity IS NOT OLD.quantity
  OR NEW.unit_cost_minor IS NOT OLD.unit_cost_minor
  OR NEW.total_cost_minor IS NOT OLD.total_cost_minor
  OR NEW.stock_movement_id IS NOT OLD.stock_movement_id
  OR (NEW.product_id IS NOT OLD.product_id
      AND (NEW.product_id IS NOT NULL OR OLD.product_id IS NULL))
BEGIN
    SELECT RAISE(ABORT, 'stock purchase lines are append-only');
END;

CREATE TRIGGER stock_purchase_lines_no_delete
BEFORE DELETE ON stock_purchase_lines BEGIN
    SELECT RAISE(ABORT, 'stock purchase lines are append-only');
END;

CREATE TRIGGER stock_purchase_payments_no_update
BEFORE UPDATE ON stock_purchase_payments BEGIN
    SELECT RAISE(ABORT, 'stock purchase payments are append-only');
END;

CREATE TRIGGER stock_purchase_payments_no_delete
BEFORE DELETE ON stock_purchase_payments BEGIN
    SELECT RAISE(ABORT, 'stock purchase payments are append-only');
END;

-- Preserve the drawer position of a shift that was open when this migration
-- runs. Older closed shifts keep their stored close snapshots.
UPDATE shifts
SET opening_cash_snapshot_minor = opening_float_minor
    + COALESCE((SELECT SUM(total_minor) FROM sales
                WHERE shift_id = shifts.id AND payment_method = 'cash'), 0)
    + COALESCE((SELECT SUM(amount_minor) FROM debt_ledger_entries
                WHERE shift_id = shifts.id AND entry_type = 'payment'
                  AND payment_method = 'cash'), 0)
    - COALESCE((SELECT SUM(rs.amount_minor) FROM return_settlements rs
                JOIN returns r ON r.id = rs.return_id
                WHERE r.shift_id = shifts.id AND rs.kind = 'cash'), 0)
WHERE is_open = 1 AND ended_at IS NULL;
