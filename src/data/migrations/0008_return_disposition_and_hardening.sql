-- Return dispositions, customer merge history, and append-only hardening.
-- No table rebuilds.

ALTER TABLE return_items
    ADD COLUMN disposition TEXT NOT NULL DEFAULT 'sellable'
    CHECK (disposition IN ('sellable','damaged','write_off'));

ALTER TABLE debt_customers
    ADD COLUMN merged_into_id INTEGER NULL REFERENCES debt_customers(id);

CREATE INDEX debt_customers_merged ON debt_customers(merged_into_id);

-- The final active administrator cannot be deleted directly either.
CREATE TRIGGER users_last_active_admin_delete
BEFORE DELETE ON users
WHEN OLD.is_active = 1 AND OLD.role = 'admin'
 AND (SELECT COUNT(*) FROM users WHERE is_active = 1 AND role = 'admin') = 1
BEGIN
    SELECT RAISE(ABORT, 'last admin');
END;

-- Hard deletion is only allowed after the service has written off stock and
-- recorded a permanent identity tombstone.
CREATE TRIGGER products_guarded_delete
BEFORE DELETE ON products
WHEN OLD.stock_qty <> 0
 OR NOT EXISTS (
     SELECT 1 FROM product_tombstones WHERE original_product_id = OLD.id
 )
BEGIN
    SELECT RAISE(ABORT, 'product delete forbidden');
END;

-- Debt origin and principal are immutable; only the balance projection and
-- operational fields may change.
CREATE TRIGGER debts_immutable
BEFORE UPDATE ON debts
WHEN NEW.sale_id IS NOT OLD.sale_id
  OR NEW.customer_id IS NOT OLD.customer_id
  OR NEW.customer_name_snapshot IS NOT OLD.customer_name_snapshot
  OR NEW.principal_minor IS NOT OLD.principal_minor
  OR NEW.initial_payment_minor IS NOT OLD.initial_payment_minor
  OR NEW.initial_outstanding_minor IS NOT OLD.initial_outstanding_minor
  OR NEW.created_by IS NOT OLD.created_by
  OR NEW.shift_id IS NOT OLD.shift_id
  OR NEW.created_at IS NOT OLD.created_at
  OR NEW.client_operation_id IS NOT OLD.client_operation_id
BEGIN
    SELECT RAISE(ABORT, 'debts are append-only');
END;

-- Authorization identity/hash and scope are immutable; lifecycle columns stay
-- mutable through the conditional consumption/revocation paths.
CREATE TRIGGER stock_keys_immutable
BEFORE UPDATE ON stock_authorization_keys
WHEN NEW.public_selector IS NOT OLD.public_selector
  OR NEW.code_hash IS NOT OLD.code_hash
  OR NEW.cashier_id IS NOT OLD.cashier_id
  OR NEW.issued_by_user_id IS NOT OLD.issued_by_user_id
  OR NEW.original_product_id IS NOT OLD.original_product_id
  OR NEW.product_name_snapshot IS NOT OLD.product_name_snapshot
  OR NEW.product_sku_snapshot IS NOT OLD.product_sku_snapshot
  OR NEW.max_quantity IS NOT OLD.max_quantity
  OR NEW.created_at IS NOT OLD.created_at
  OR NEW.expires_at IS NOT OLD.expires_at
BEGIN
    SELECT RAISE(ABORT, 'stock keys are append-only');
END;
