-- RBAC, single-use stock authorization, historical product deletion, and
-- customer receivables. The migration runner disables foreign keys around this
-- table-rebuild migration and requires foreign_key_check before commit.

-- ---------------------------------------------------------------------------
-- RBAC: never remove the final active administrator.
-- ---------------------------------------------------------------------------
CREATE TRIGGER users_last_active_admin_update
BEFORE UPDATE OF role, is_active ON users
WHEN OLD.is_active = 1 AND OLD.role = 'admin'
 AND (NEW.is_active <> 1 OR NEW.role <> 'admin')
 AND (SELECT COUNT(*) FROM users WHERE is_active = 1 AND role = 'admin') = 1
BEGIN
    SELECT RAISE(ABORT, 'last admin');
END;

INSERT INTO app_meta(key, value)
SELECT 'rbac_role_review_pending', '1' WHERE EXISTS (SELECT 1 FROM users)
  AND NOT EXISTS (SELECT 1 FROM app_meta WHERE key = 'rbac_role_review_pending');

-- ---------------------------------------------------------------------------
-- Tender: add credit while preserving every sale and counter.
-- ---------------------------------------------------------------------------
CREATE TABLE sales_new (
    id INTEGER PRIMARY KEY,
    receipt_no TEXT NOT NULL UNIQUE,
    shift_id INTEGER NOT NULL REFERENCES shifts(id),
    cashier_id INTEGER NOT NULL REFERENCES users(id),
    subtotal_minor INTEGER NOT NULL,
    discount_total_minor INTEGER NOT NULL DEFAULT 0,
    tax_total_minor INTEGER NOT NULL DEFAULT 0,
    total_minor INTEGER NOT NULL CHECK (total_minor > 0),
    payment_method TEXT NOT NULL CHECK (payment_method IN ('cash','card','credit')),
    cash_received_minor INTEGER NULL,
    change_minor INTEGER NULL,
    status TEXT NOT NULL CHECK (status IN ('completed','partially_refunded','fully_refunded')),
    return_window_days INTEGER NOT NULL,
    return_deadline_at INTEGER NULL,
    tax_rate_bps INTEGER NOT NULL DEFAULT 0,
    tax_inclusive INTEGER NOT NULL DEFAULT 1,
    created_at INTEGER NOT NULL
);
INSERT INTO sales_new SELECT * FROM sales;
DROP TABLE sales;
ALTER TABLE sales_new RENAME TO sales;
CREATE INDEX sales_created ON sales(created_at);
CREATE INDEX sales_cashier ON sales(cashier_id);
CREATE INDEX sales_shift ON sales(shift_id);
CREATE TRIGGER sales_no_delete BEFORE DELETE ON sales BEGIN
    SELECT RAISE(ABORT, 'sales are append-only');
END;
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

CREATE TABLE returns_new (
    id INTEGER PRIMARY KEY,
    return_no TEXT NOT NULL UNIQUE,
    sale_id INTEGER NOT NULL REFERENCES sales(id),
    shift_id INTEGER NOT NULL REFERENCES shifts(id),
    processed_by INTEGER NOT NULL REFERENCES users(id),
    approved_by INTEGER NULL REFERENCES users(id),
    approval_reason TEXT NULL,
    reason TEXT NOT NULL,
    total_minor INTEGER NOT NULL CHECK (total_minor > 0),
    payment_method TEXT NOT NULL CHECK (payment_method IN ('cash','card','credit')),
    note TEXT NULL,
    created_at INTEGER NOT NULL
);
INSERT INTO returns_new SELECT * FROM returns;
DROP TABLE returns;
ALTER TABLE returns_new RENAME TO returns;
CREATE INDEX returns_sale ON returns(sale_id);
CREATE INDEX returns_created ON returns(created_at);
CREATE INDEX returns_shift ON returns(shift_id);
CREATE TRIGGER returns_no_delete BEFORE DELETE ON returns BEGIN
    SELECT RAISE(ABORT, 'returns are append-only');
END;
CREATE TRIGGER returns_no_update BEFORE UPDATE ON returns BEGIN
    SELECT RAISE(ABORT, 'returns are append-only');
END;

-- ---------------------------------------------------------------------------
-- Historical product links: current link may detach once; original identity is
-- permanent. New sale lines always point to the current product on insertion.
-- ---------------------------------------------------------------------------
CREATE TABLE sale_items_new (
    id INTEGER PRIMARY KEY,
    sale_id INTEGER NOT NULL REFERENCES sales(id),
    product_id INTEGER NULL REFERENCES products(id) ON DELETE SET NULL,
    original_product_id INTEGER NOT NULL,
    name_snapshot TEXT NOT NULL,
    sku_snapshot TEXT NOT NULL,
    unit_snapshot TEXT NOT NULL,
    unit_price_minor INTEGER NOT NULL,
    discount_minor INTEGER NOT NULL DEFAULT 0,
    quantity INTEGER NOT NULL CHECK (quantity > 0),
    tax_minor INTEGER NOT NULL DEFAULT 0,
    final_amount_minor INTEGER NOT NULL CHECK (final_amount_minor > 0),
    cost_snapshot_minor INTEGER NOT NULL DEFAULT 0,
    refunded_quantity INTEGER NOT NULL DEFAULT 0 CHECK (refunded_quantity >= 0),
    refunded_amount_minor INTEGER NOT NULL DEFAULT 0 CHECK (refunded_amount_minor >= 0)
);
INSERT INTO sale_items_new
SELECT id, sale_id, product_id, product_id, name_snapshot, sku_snapshot,
       unit_snapshot, unit_price_minor, discount_minor, quantity, tax_minor,
       final_amount_minor, cost_snapshot_minor, refunded_quantity, refunded_amount_minor
FROM sale_items;
DROP TRIGGER IF EXISTS return_items_bounds;
DROP TABLE sale_items;
ALTER TABLE sale_items_new RENAME TO sale_items;
CREATE INDEX sale_items_sale ON sale_items(sale_id);
CREATE INDEX sale_items_product ON sale_items(original_product_id);
CREATE TRIGGER sale_items_no_delete BEFORE DELETE ON sale_items BEGIN
    SELECT RAISE(ABORT, 'sale items are append-only');
END;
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
  OR (NEW.product_id IS NOT OLD.product_id
      AND (NEW.product_id IS NOT NULL OR OLD.product_id IS NULL))
BEGIN
    SELECT RAISE(ABORT, 'sale items are append-only');
END;
CREATE TRIGGER sale_items_refund_bounds
BEFORE UPDATE ON sale_items
WHEN NEW.refunded_quantity > NEW.quantity
  OR NEW.refunded_amount_minor > NEW.final_amount_minor
BEGIN
    SELECT RAISE(ABORT, 'refund exceeds sale line');
END;
CREATE TRIGGER sale_items_refunds_nondecreasing
BEFORE UPDATE ON sale_items
WHEN NEW.refunded_quantity < OLD.refunded_quantity
  OR NEW.refunded_amount_minor < OLD.refunded_amount_minor
BEGIN
    SELECT RAISE(ABORT, 'refunds must not decrease');
END;
CREATE TRIGGER sale_items_live_product_insert
BEFORE INSERT ON sale_items
WHEN NEW.product_id IS NULL
  OR NEW.original_product_id <> NEW.product_id
  OR NOT EXISTS (SELECT 1 FROM products WHERE id = NEW.product_id)
BEGIN
    SELECT RAISE(ABORT, 'sale product missing');
END;
CREATE TRIGGER return_items_bounds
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

-- ---------------------------------------------------------------------------
-- Stock history: preserve original labels and append-only values.
-- ---------------------------------------------------------------------------
CREATE TABLE stock_movements_new (
    id INTEGER PRIMARY KEY,
    product_id INTEGER NULL REFERENCES products(id) ON DELETE SET NULL,
    original_product_id INTEGER NOT NULL,
    product_name_snapshot TEXT NOT NULL,
    product_sku_snapshot TEXT NOT NULL,
    delta INTEGER NOT NULL,
    balance_after INTEGER NOT NULL CHECK (balance_after >= 0),
    movement_type TEXT NOT NULL CHECK (
        movement_type IN ('initial','sale','return','adjustment','stocktake','damage','deletion')
    ),
    sale_id INTEGER NULL REFERENCES sales(id),
    return_id INTEGER NULL REFERENCES returns(id),
    actor_id INTEGER NOT NULL REFERENCES users(id),
    reason TEXT NULL,
    created_at INTEGER NOT NULL
);
INSERT INTO stock_movements_new
SELECT m.id, m.product_id, m.product_id, p.name, p.sku, m.delta, m.balance_after,
       m.movement_type, m.sale_id, m.return_id, m.actor_id, m.reason, m.created_at
FROM stock_movements m JOIN products p ON p.id = m.product_id;
DROP TABLE stock_movements;
ALTER TABLE stock_movements_new RENAME TO stock_movements;
CREATE INDEX stock_movements_product ON stock_movements(original_product_id, created_at);
CREATE INDEX stock_movements_time ON stock_movements(created_at);
CREATE TRIGGER stock_movements_no_update
BEFORE UPDATE ON stock_movements
WHEN NEW.original_product_id IS NOT OLD.original_product_id
  OR NEW.product_name_snapshot IS NOT OLD.product_name_snapshot
  OR NEW.product_sku_snapshot IS NOT OLD.product_sku_snapshot
  OR NEW.delta IS NOT OLD.delta
  OR NEW.balance_after IS NOT OLD.balance_after
  OR NEW.movement_type IS NOT OLD.movement_type
  OR NEW.sale_id IS NOT OLD.sale_id
  OR NEW.return_id IS NOT OLD.return_id
  OR NEW.actor_id IS NOT OLD.actor_id
  OR NEW.reason IS NOT OLD.reason
  OR NEW.created_at IS NOT OLD.created_at
  OR NEW.product_id IS NOT NULL
  OR OLD.product_id IS NULL
BEGIN
    SELECT RAISE(ABORT, 'stock movements are append-only');
END;
CREATE TRIGGER stock_movements_no_delete
BEFORE DELETE ON stock_movements
BEGIN
    SELECT RAISE(ABORT, 'stock movements are append-only');
END;
CREATE TRIGGER stock_movements_live_product_insert
BEFORE INSERT ON stock_movements
WHEN NEW.product_id IS NULL
  OR NEW.original_product_id <> NEW.product_id
  OR NOT EXISTS (SELECT 1 FROM products WHERE id = NEW.product_id)
BEGIN
    SELECT RAISE(ABORT, 'stock product missing');
END;

-- Product IDs are allocated above a durable high-water mark, never from the
-- current maximum alone (which can decrease after deleting the highest ID).
CREATE TABLE product_identity_sequence (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    last_id INTEGER NOT NULL
);
INSERT INTO product_identity_sequence(singleton, last_id)
SELECT 1, COALESCE(MAX(id), 0) FROM products;

CREATE TABLE product_tombstones (
    original_product_id INTEGER PRIMARY KEY,
    sku TEXT NOT NULL UNIQUE,
    barcode TEXT NULL UNIQUE,
    name TEXT NOT NULL,
    deleted_by INTEGER NOT NULL REFERENCES users(id),
    deleted_at INTEGER NOT NULL,
    reason TEXT NOT NULL,
    stock_at_deletion INTEGER NOT NULL CHECK (stock_at_deletion >= 0),
    deletion_movement_id INTEGER NULL UNIQUE REFERENCES stock_movements(id)
);
CREATE TRIGGER product_tombstones_no_update
BEFORE UPDATE ON product_tombstones BEGIN
    SELECT RAISE(ABORT, 'product tombstones are append-only');
END;
CREATE TRIGGER product_tombstones_no_delete
BEFORE DELETE ON product_tombstones BEGIN
    SELECT RAISE(ABORT, 'product tombstones are append-only');
END;
DROP TRIGGER IF EXISTS products_no_delete;

-- ---------------------------------------------------------------------------
-- Single-use stock authorization keys.
-- ---------------------------------------------------------------------------
CREATE TABLE stock_authorization_keys (
    id INTEGER PRIMARY KEY,
    public_selector TEXT NOT NULL UNIQUE,
    code_hash TEXT NOT NULL,
    cashier_id INTEGER NOT NULL REFERENCES users(id),
    issued_by_user_id INTEGER NOT NULL REFERENCES users(id),
    product_id INTEGER NULL REFERENCES products(id) ON DELETE SET NULL,
    original_product_id INTEGER NOT NULL,
    product_name_snapshot TEXT NOT NULL,
    product_sku_snapshot TEXT NOT NULL,
    max_quantity INTEGER NOT NULL CHECK (max_quantity > 0),
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    used_at INTEGER NULL,
    used_shift_id INTEGER NULL REFERENCES shifts(id),
    used_stock_movement_id INTEGER NULL UNIQUE REFERENCES stock_movements(id),
    revoked_at INTEGER NULL,
    revoked_by INTEGER NULL REFERENCES users(id),
    revoke_reason TEXT NULL
);
CREATE INDEX stock_keys_cashier ON stock_authorization_keys(cashier_id, created_at);
CREATE INDEX stock_keys_product ON stock_authorization_keys(original_product_id);
CREATE INDEX stock_keys_status ON stock_authorization_keys(used_at, revoked_at, expires_at);

-- ---------------------------------------------------------------------------
-- Customers and receivables.
-- ---------------------------------------------------------------------------
CREATE TABLE debt_customers (
    id INTEGER PRIMARY KEY,
    linked_user_id INTEGER NULL UNIQUE REFERENCES users(id),
    name TEXT NOT NULL,
    normalized_name TEXT NOT NULL,
    note TEXT NULL,
    created_by INTEGER NOT NULL REFERENCES users(id),
    created_at INTEGER NOT NULL
);
CREATE INDEX debt_customers_name ON debt_customers(normalized_name);

CREATE TABLE debts (
    id INTEGER PRIMARY KEY,
    sale_id INTEGER NOT NULL UNIQUE REFERENCES sales(id),
    customer_id INTEGER NOT NULL REFERENCES debt_customers(id),
    customer_name_snapshot TEXT NOT NULL,
    principal_minor INTEGER NOT NULL CHECK (principal_minor > 0),
    initial_payment_minor INTEGER NOT NULL DEFAULT 0 CHECK (initial_payment_minor >= 0),
    initial_outstanding_minor INTEGER NOT NULL CHECK (initial_outstanding_minor > 0),
    outstanding_minor INTEGER NOT NULL CHECK (outstanding_minor >= 0),
    status TEXT NOT NULL CHECK (status IN ('open','partial','settled')),
    created_by INTEGER NOT NULL REFERENCES users(id),
    shift_id INTEGER NOT NULL REFERENCES shifts(id),
    created_at INTEGER NOT NULL,
    due_at INTEGER NULL,
    note TEXT NULL,
    client_operation_id TEXT NOT NULL,
    CHECK (initial_payment_minor < principal_minor),
    CHECK (initial_outstanding_minor = principal_minor - initial_payment_minor),
    CHECK (outstanding_minor <= principal_minor),
    UNIQUE(created_by, client_operation_id)
);
CREATE INDEX debts_customer ON debts(customer_id);
CREATE INDEX debts_status ON debts(status, due_at);
CREATE INDEX debts_created ON debts(created_at);

CREATE TABLE debt_ledger_entries (
    id INTEGER PRIMARY KEY,
    debt_id INTEGER NOT NULL REFERENCES debts(id),
    entry_type TEXT NOT NULL CHECK (entry_type IN ('charge','payment','return_reduction')),
    amount_minor INTEGER NOT NULL CHECK (amount_minor > 0),
    balance_after_minor INTEGER NOT NULL CHECK (balance_after_minor >= 0),
    payment_method TEXT NULL CHECK (payment_method IN ('cash','card')),
    cash_received_minor INTEGER NULL,
    change_minor INTEGER NULL,
    return_id INTEGER NULL REFERENCES returns(id),
    actor_id INTEGER NOT NULL REFERENCES users(id),
    shift_id INTEGER NOT NULL REFERENCES shifts(id),
    created_at INTEGER NOT NULL,
    client_operation_id TEXT NULL,
    CHECK (
        (entry_type = 'payment' AND payment_method IS NOT NULL)
        OR (entry_type <> 'payment' AND payment_method IS NULL)
    ),
    UNIQUE(actor_id, client_operation_id)
);
CREATE UNIQUE INDEX debt_one_charge ON debt_ledger_entries(debt_id)
    WHERE entry_type = 'charge';
CREATE UNIQUE INDEX debt_one_return_reduction ON debt_ledger_entries(return_id)
    WHERE entry_type = 'return_reduction' AND return_id IS NOT NULL;
CREATE INDEX debt_ledger_debt ON debt_ledger_entries(debt_id, id);
CREATE INDEX debt_ledger_created ON debt_ledger_entries(created_at);
CREATE TRIGGER debt_ledger_no_update BEFORE UPDATE ON debt_ledger_entries BEGIN
    SELECT RAISE(ABORT, 'debt ledger is append-only');
END;
CREATE TRIGGER debt_ledger_no_delete BEFORE DELETE ON debt_ledger_entries BEGIN
    SELECT RAISE(ABORT, 'debt ledger is append-only');
END;

CREATE TABLE return_settlements (
    id INTEGER PRIMARY KEY,
    return_id INTEGER NOT NULL REFERENCES returns(id),
    kind TEXT NOT NULL CHECK (kind IN ('debt_reduction','cash','card')),
    amount_minor INTEGER NOT NULL CHECK (amount_minor > 0),
    debt_ledger_entry_id INTEGER NULL UNIQUE REFERENCES debt_ledger_entries(id),
    UNIQUE(return_id, kind)
);
CREATE INDEX return_settlements_return ON return_settlements(return_id);
CREATE INDEX return_settlements_kind ON return_settlements(kind);
INSERT INTO return_settlements(return_id, kind, amount_minor)
SELECT id, payment_method, total_minor FROM returns;
CREATE TRIGGER return_settlements_no_update BEFORE UPDATE ON return_settlements BEGIN
    SELECT RAISE(ABORT, 'return settlements are append-only');
END;
CREATE TRIGGER return_settlements_no_delete BEFORE DELETE ON return_settlements BEGIN
    SELECT RAISE(ABORT, 'return settlements are append-only');
END;
