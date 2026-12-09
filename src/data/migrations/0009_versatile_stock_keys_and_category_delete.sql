-- Versatile stock authorization keys (one key, many stock-in lines) and
-- admin category deletion (products are deleted by the service first).

DROP TRIGGER IF EXISTS categories_no_delete;

ALTER TABLE stock_authorization_keys RENAME TO stock_authorization_keys_legacy;
DROP INDEX IF EXISTS stock_keys_cashier;
DROP INDEX IF EXISTS stock_keys_status;

CREATE TABLE stock_authorization_keys (
    id INTEGER PRIMARY KEY,
    public_selector TEXT NOT NULL UNIQUE,
    code_hash TEXT NOT NULL,
    cashier_id INTEGER NOT NULL REFERENCES users(id),
    issued_by_user_id INTEGER NOT NULL REFERENCES users(id),
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    used_at INTEGER NULL,
    used_shift_id INTEGER NULL REFERENCES shifts(id),
    revoked_at INTEGER NULL,
    revoked_by INTEGER NULL REFERENCES users(id),
    revoke_reason TEXT NULL,
    CHECK ((used_at IS NULL) = (used_shift_id IS NULL)),
    CHECK ((revoked_at IS NULL) = (revoked_by IS NULL))
);
CREATE INDEX stock_keys_cashier ON stock_authorization_keys(cashier_id, created_at);
CREATE INDEX stock_keys_status
    ON stock_authorization_keys(used_at, revoked_at, expires_at);

INSERT INTO stock_authorization_keys(
    id, public_selector, code_hash, cashier_id, issued_by_user_id,
    created_at, expires_at, used_at, used_shift_id, revoked_at, revoked_by, revoke_reason
)
SELECT id, public_selector, code_hash, cashier_id, issued_by_user_id,
       created_at, expires_at, used_at, used_shift_id, revoked_at, revoked_by, revoke_reason
FROM stock_authorization_keys_legacy;

CREATE TABLE stock_key_usage_lines (
    id INTEGER PRIMARY KEY,
    key_id INTEGER NOT NULL REFERENCES stock_authorization_keys(id),
    stock_movement_id INTEGER NOT NULL UNIQUE REFERENCES stock_movements(id),
    product_id INTEGER NULL REFERENCES products(id) ON DELETE SET NULL,
    original_product_id INTEGER NOT NULL,
    product_name_snapshot TEXT NOT NULL,
    product_sku_snapshot TEXT NOT NULL,
    quantity INTEGER NOT NULL CHECK (quantity > 0),
    balance_before INTEGER NOT NULL CHECK (balance_before >= 0),
    balance_after INTEGER NOT NULL CHECK (balance_after >= 0),
    created_at INTEGER NOT NULL
);
CREATE INDEX stock_key_usage_key ON stock_key_usage_lines(key_id);
CREATE INDEX stock_key_usage_product
    ON stock_key_usage_lines(original_product_id, created_at);

INSERT INTO stock_key_usage_lines(
    key_id, stock_movement_id, product_id, original_product_id,
    product_name_snapshot, product_sku_snapshot, quantity,
    balance_before, balance_after, created_at
)
SELECT k.id, m.id, m.product_id, k.original_product_id,
       k.product_name_snapshot, k.product_sku_snapshot, m.delta,
       m.balance_after - m.delta, m.balance_after, m.created_at
FROM stock_authorization_keys_legacy k
JOIN stock_movements m ON m.id = k.used_stock_movement_id
WHERE k.used_at IS NOT NULL AND m.delta > 0;

-- Product-specific unused keys cannot safely become universal keys.
UPDATE stock_authorization_keys
SET revoked_at = CAST(strftime('%s', 'now') AS INTEGER) * 1000,
    revoked_by = issued_by_user_id,
    revoke_reason = 'Replaced by versatile authorization'
WHERE used_at IS NULL AND revoked_at IS NULL
  AND id IN (
      SELECT id FROM stock_authorization_keys_legacy
      WHERE used_at IS NULL AND revoked_at IS NULL
  );

DROP TABLE stock_authorization_keys_legacy;

CREATE TRIGGER stock_keys_immutable
BEFORE UPDATE ON stock_authorization_keys
WHEN NEW.public_selector IS NOT OLD.public_selector
  OR NEW.code_hash IS NOT OLD.code_hash
  OR NEW.cashier_id IS NOT OLD.cashier_id
  OR NEW.issued_by_user_id IS NOT OLD.issued_by_user_id
  OR NEW.created_at IS NOT OLD.created_at
  OR NEW.expires_at IS NOT OLD.expires_at
BEGIN
    SELECT RAISE(ABORT, 'stock keys are append-only');
END;

CREATE TRIGGER stock_key_usage_no_delete
BEFORE DELETE ON stock_key_usage_lines
BEGIN
    SELECT RAISE(ABORT, 'stock key usage is append-only');
END;

CREATE TRIGGER stock_key_usage_immutable
BEFORE UPDATE ON stock_key_usage_lines
WHEN NEW.key_id IS NOT OLD.key_id
  OR NEW.stock_movement_id IS NOT OLD.stock_movement_id
  OR NEW.original_product_id IS NOT OLD.original_product_id
  OR NEW.product_name_snapshot IS NOT OLD.product_name_snapshot
  OR NEW.product_sku_snapshot IS NOT OLD.product_sku_snapshot
  OR NEW.quantity IS NOT OLD.quantity
  OR NEW.balance_before IS NOT OLD.balance_before
  OR NEW.balance_after IS NOT OLD.balance_after
  OR NEW.created_at IS NOT OLD.created_at
  OR (NEW.product_id IS NOT OLD.product_id
      AND (NEW.product_id IS NOT NULL OR OLD.product_id IS NULL))
BEGIN
    SELECT RAISE(ABORT, 'stock key usage is append-only');
END;
