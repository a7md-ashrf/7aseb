-- A stock key now authorizes a configurable number of multi-line uses.

ALTER TABLE stock_authorization_keys
    ADD COLUMN max_uses INTEGER NOT NULL DEFAULT 1 CHECK (max_uses > 0);
ALTER TABLE stock_authorization_keys
    ADD COLUMN used_count INTEGER NOT NULL DEFAULT 0
    CHECK (used_count >= 0 AND used_count <= max_uses);
ALTER TABLE stock_key_usage_lines
    ADD COLUMN use_batch TEXT NOT NULL DEFAULT '';

UPDATE stock_key_usage_lines
SET use_batch = 'legacy-' || key_id
WHERE use_batch = '';

UPDATE stock_authorization_keys
SET used_count = COALESCE((
    SELECT COUNT(DISTINCT use_batch)
    FROM stock_key_usage_lines
    WHERE key_id = stock_authorization_keys.id
), 0);

UPDATE stock_authorization_keys
SET max_uses = CASE
    WHEN used_at IS NOT NULL THEN MAX(1, used_count)
    ELSE used_count + 1
END;

CREATE INDEX stock_key_usage_batch ON stock_key_usage_lines(key_id, use_batch);

DROP TRIGGER IF EXISTS stock_keys_immutable;
CREATE TRIGGER stock_keys_immutable
BEFORE UPDATE ON stock_authorization_keys
WHEN NEW.public_selector IS NOT OLD.public_selector
  OR NEW.code_hash IS NOT OLD.code_hash
  OR NEW.cashier_id IS NOT OLD.cashier_id
  OR NEW.issued_by_user_id IS NOT OLD.issued_by_user_id
  OR NEW.created_at IS NOT OLD.created_at
  OR NEW.expires_at IS NOT OLD.expires_at
  OR NEW.max_uses IS NOT OLD.max_uses
BEGIN
    SELECT RAISE(ABORT, 'stock keys are append-only');
END;
