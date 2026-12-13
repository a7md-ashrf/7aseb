-- Enforce the key use limit in the database, not only in service code.
CREATE TRIGGER stock_key_usage_limits
BEFORE INSERT ON stock_key_usage_lines
WHEN EXISTS (
    SELECT 1 FROM stock_authorization_keys k
    WHERE k.id = NEW.key_id
      AND (
          k.used_at IS NOT NULL
          OR k.revoked_at IS NOT NULL
          OR k.expires_at <= NEW.created_at
          OR (
              SELECT COUNT(DISTINCT u.use_batch)
              FROM stock_key_usage_lines u
              WHERE u.key_id = NEW.key_id AND u.use_batch <> NEW.use_batch
          ) >= k.max_uses
      )
)
BEGIN
    SELECT RAISE(ABORT, 'stock key exhausted');
END;
