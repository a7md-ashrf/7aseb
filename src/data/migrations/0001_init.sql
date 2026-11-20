PRAGMA foreign_keys = ON;

CREATE TABLE users (
    id INTEGER PRIMARY KEY,
    username TEXT NOT NULL UNIQUE,
    display_name TEXT NOT NULL,
    password_hash TEXT NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('admin','cashier')),
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)),
    must_change_password INTEGER NOT NULL DEFAULT 0 CHECK (must_change_password IN (0,1)),
    failed_login_count INTEGER NOT NULL DEFAULT 0,
    locked_until INTEGER NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    password_changed_at INTEGER NULL,
    created_by INTEGER NULL REFERENCES users(id),
    last_login_at INTEGER NULL
);

CREATE TABLE admin_recovery_codes (
    id INTEGER PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users(id),
    code_hash TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    used_at INTEGER NULL
);

CREATE UNIQUE INDEX admin_recovery_one_active
    ON admin_recovery_codes(user_id) WHERE used_at IS NULL;

CREATE TABLE shifts (
    id INTEGER PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users(id),
    started_at INTEGER NOT NULL,
    ended_at INTEGER NULL,
    is_open INTEGER NOT NULL DEFAULT 1 CHECK (is_open IN (0,1)),
    opening_float_minor INTEGER NOT NULL DEFAULT 0,
    counted_cash_minor INTEGER NULL,
    expected_cash_minor INTEGER NULL,
    variance_minor INTEGER NULL,
    close_note TEXT NULL,
    end_reason TEXT NULL,
    ended_by_user_id INTEGER NULL REFERENCES users(id),
    last_activity_at INTEGER NULL
);

CREATE UNIQUE INDEX shifts_one_open ON shifts(is_open) WHERE is_open = 1;
CREATE INDEX shifts_user_started ON shifts(user_id, started_at);

CREATE TABLE auth_events (
    id INTEGER PRIMARY KEY,
    user_id INTEGER NULL REFERENCES users(id),
    username_attempted TEXT NULL,
    event_type TEXT NOT NULL,
    occurred_at INTEGER NOT NULL,
    details_json TEXT NULL
);
CREATE INDEX auth_events_time ON auth_events(occurred_at);

CREATE TABLE categories (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    normalized_name TEXT NOT NULL,
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE INDEX categories_normalized ON categories(normalized_name);

CREATE TABLE products (
    id INTEGER PRIMARY KEY,
    sku TEXT NOT NULL UNIQUE,
    barcode TEXT NULL UNIQUE,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    category_id INTEGER NULL REFERENCES categories(id),
    unit TEXT NOT NULL DEFAULT 'قطعة',
    price_minor INTEGER NOT NULL CHECK (price_minor > 0),
    discount_price_minor INTEGER NULL CHECK (
        discount_price_minor IS NULL
        OR (discount_price_minor > 0 AND discount_price_minor < price_minor)
    ),
    cost_minor INTEGER NOT NULL DEFAULT 0 CHECK (cost_minor >= 0),
    stock_qty INTEGER NOT NULL DEFAULT 0 CHECK (stock_qty >= 0),
    reorder_level INTEGER NOT NULL DEFAULT 0 CHECK (reorder_level >= 0),
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)),
    search_text TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE INDEX products_active ON products(is_active);
CREATE INDEX products_category ON products(category_id);
CREATE INDEX products_name ON products(name);

CREATE TABLE product_images (
    product_id INTEGER PRIMARY KEY REFERENCES products(id),
    mime_type TEXT NOT NULL,
    bytes BLOB NOT NULL,
    width INTEGER NOT NULL,
    height INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE sales (
    id INTEGER PRIMARY KEY,
    receipt_no TEXT NOT NULL UNIQUE,
    shift_id INTEGER NOT NULL REFERENCES shifts(id),
    cashier_id INTEGER NOT NULL REFERENCES users(id),
    subtotal_minor INTEGER NOT NULL,
    discount_total_minor INTEGER NOT NULL DEFAULT 0,
    tax_total_minor INTEGER NOT NULL DEFAULT 0,
    total_minor INTEGER NOT NULL CHECK (total_minor > 0),
    payment_method TEXT NOT NULL CHECK (payment_method IN ('cash','card')),
    cash_received_minor INTEGER NULL,
    change_minor INTEGER NULL,
    status TEXT NOT NULL CHECK (status IN ('completed','partially_refunded','fully_refunded')),
    return_window_days INTEGER NOT NULL,
    return_deadline_at INTEGER NULL,
    tax_rate_bps INTEGER NOT NULL DEFAULT 0,
    tax_inclusive INTEGER NOT NULL DEFAULT 1,
    created_at INTEGER NOT NULL
);
CREATE INDEX sales_created ON sales(created_at);
CREATE INDEX sales_cashier ON sales(cashier_id);
CREATE INDEX sales_shift ON sales(shift_id);

CREATE TABLE sale_items (
    id INTEGER PRIMARY KEY,
    sale_id INTEGER NOT NULL REFERENCES sales(id),
    product_id INTEGER NOT NULL REFERENCES products(id),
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
CREATE INDEX sale_items_sale ON sale_items(sale_id);

CREATE TABLE returns (
    id INTEGER PRIMARY KEY,
    return_no TEXT NOT NULL UNIQUE,
    sale_id INTEGER NOT NULL REFERENCES sales(id),
    shift_id INTEGER NOT NULL REFERENCES shifts(id),
    processed_by INTEGER NOT NULL REFERENCES users(id),
    approved_by INTEGER NULL REFERENCES users(id),
    approval_reason TEXT NULL,
    reason TEXT NOT NULL,
    total_minor INTEGER NOT NULL CHECK (total_minor > 0),
    payment_method TEXT NOT NULL CHECK (payment_method IN ('cash','card')),
    note TEXT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX returns_sale ON returns(sale_id);
CREATE INDEX returns_created ON returns(created_at);
CREATE INDEX returns_shift ON returns(shift_id);

CREATE TABLE return_items (
    id INTEGER PRIMARY KEY,
    return_id INTEGER NOT NULL REFERENCES returns(id),
    sale_item_id INTEGER NOT NULL REFERENCES sale_items(id),
    quantity INTEGER NOT NULL CHECK (quantity > 0),
    refund_amount_minor INTEGER NOT NULL CHECK (refund_amount_minor > 0),
    UNIQUE(return_id, sale_item_id)
);
CREATE INDEX return_items_return ON return_items(return_id);

CREATE TABLE stock_movements (
    id INTEGER PRIMARY KEY,
    product_id INTEGER NOT NULL REFERENCES products(id),
    delta INTEGER NOT NULL,
    balance_after INTEGER NOT NULL CHECK (balance_after >= 0),
    movement_type TEXT NOT NULL CHECK (
        movement_type IN ('initial','sale','return','adjustment','stocktake','damage')
    ),
    sale_id INTEGER NULL REFERENCES sales(id),
    return_id INTEGER NULL REFERENCES returns(id),
    actor_id INTEGER NOT NULL REFERENCES users(id),
    reason TEXT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX stock_movements_product ON stock_movements(product_id, created_at);
CREATE INDEX stock_movements_time ON stock_movements(created_at);

CREATE TABLE settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    updated_by INTEGER NULL REFERENCES users(id)
);

CREATE TABLE audit_events (
    id INTEGER PRIMARY KEY,
    actor_id INTEGER NULL REFERENCES users(id),
    action TEXT NOT NULL,
    entity_type TEXT NOT NULL,
    entity_id TEXT NULL,
    details_json TEXT NULL,
    shift_id INTEGER NULL REFERENCES shifts(id),
    created_at INTEGER NOT NULL
);
CREATE INDEX audit_events_time ON audit_events(created_at);
CREATE INDEX audit_events_actor ON audit_events(actor_id);
CREATE INDEX audit_events_action ON audit_events(action);

CREATE TABLE receipt_counters (
    business_date TEXT NOT NULL,
    counter_type TEXT NOT NULL CHECK (counter_type IN ('sale','return')),
    next_sequence INTEGER NOT NULL DEFAULT 1,
    PRIMARY KEY (business_date, counter_type)
);

CREATE TABLE app_meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE login_throttle (
    username TEXT PRIMARY KEY,
    failed_count INTEGER NOT NULL DEFAULT 0,
    locked_until INTEGER NULL,
    last_attempt_at INTEGER NOT NULL
);

CREATE VIRTUAL TABLE product_fts USING fts5(
    search_text,
    content='products',
    content_rowid='id',
    tokenize='trigram'
);

CREATE TRIGGER products_fts_ai AFTER INSERT ON products BEGIN
    INSERT INTO product_fts(rowid, search_text) VALUES (new.id, new.search_text);
END;

CREATE TRIGGER products_fts_ad AFTER DELETE ON products BEGIN
    INSERT INTO product_fts(product_fts, rowid, search_text)
    VALUES ('delete', old.id, old.search_text);
END;

CREATE TRIGGER products_fts_au AFTER UPDATE OF search_text ON products BEGIN
    INSERT INTO product_fts(product_fts, rowid, search_text)
    VALUES ('delete', old.id, old.search_text);
    INSERT INTO product_fts(rowid, search_text) VALUES (new.id, new.search_text);
END;

CREATE TRIGGER stock_movements_no_update
BEFORE UPDATE ON stock_movements
BEGIN
    SELECT RAISE(ABORT, 'stock movements are append-only');
END;

CREATE TRIGGER stock_movements_no_delete
BEFORE DELETE ON stock_movements
BEGIN
    SELECT RAISE(ABORT, 'stock movements are append-only');
END;

CREATE TRIGGER audit_events_no_update
BEFORE UPDATE ON audit_events
BEGIN
    SELECT RAISE(ABORT, 'audit events are append-only');
END;

CREATE TRIGGER audit_events_no_delete
BEFORE DELETE ON audit_events
BEGIN
    SELECT RAISE(ABORT, 'audit events are append-only');
END;

CREATE TRIGGER sales_no_delete
BEFORE DELETE ON sales
BEGIN
    SELECT RAISE(ABORT, 'sales are append-only');
END;

CREATE TRIGGER sale_items_no_delete
BEFORE DELETE ON sale_items
BEGIN
    SELECT RAISE(ABORT, 'sale items are append-only');
END;

CREATE TRIGGER returns_no_delete
BEFORE DELETE ON returns
BEGIN
    SELECT RAISE(ABORT, 'returns are append-only');
END;

CREATE TRIGGER return_items_no_delete
BEFORE DELETE ON return_items
BEGIN
    SELECT RAISE(ABORT, 'return items are append-only');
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
  OR NEW.created_at IS NOT OLD.created_at
BEGIN
    SELECT RAISE(ABORT, 'sales are append-only');
END;

CREATE TRIGGER sale_items_immutable
BEFORE UPDATE ON sale_items
WHEN NEW.sale_id IS NOT OLD.sale_id
  OR NEW.product_id IS NOT OLD.product_id
  OR NEW.name_snapshot IS NOT OLD.name_snapshot
  OR NEW.sku_snapshot IS NOT OLD.sku_snapshot
  OR NEW.unit_snapshot IS NOT OLD.unit_snapshot
  OR NEW.unit_price_minor IS NOT OLD.unit_price_minor
  OR NEW.discount_minor IS NOT OLD.discount_minor
  OR NEW.quantity IS NOT OLD.quantity
  OR NEW.tax_minor IS NOT OLD.tax_minor
  OR NEW.final_amount_minor IS NOT OLD.final_amount_minor
  OR NEW.cost_snapshot_minor IS NOT OLD.cost_snapshot_minor
BEGIN
    SELECT RAISE(ABORT, 'sale items are append-only');
END;
