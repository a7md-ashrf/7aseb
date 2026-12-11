-- One pooled treasury balance. Payment method remains a property of customer
-- sales/refunds, but not of treasury money or stock-purchase funding.

CREATE TABLE treasury_balance (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    balance_minor INTEGER NOT NULL CHECK (balance_minor >= 0),
    updated_at INTEGER NOT NULL
);

INSERT INTO treasury_balance(singleton, balance_minor, updated_at)
SELECT 1, COALESCE(SUM(balance_minor), 0), COALESCE(MAX(updated_at), 0)
FROM treasury_accounts;

CREATE TABLE treasury_ledger_entries_v2 (
    id INTEGER PRIMARY KEY,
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

INSERT INTO treasury_ledger_entries_v2(
    delta_minor, balance_after_minor, entry_type, reason, created_at
)
SELECT balance_minor, balance_minor, 'initial', 'Treasury consolidated',
       CAST(strftime('%s', 'now') AS INTEGER) * 1000
FROM treasury_balance
WHERE balance_minor > 0;

CREATE TABLE stock_purchase_payments_v2 (
    id INTEGER PRIMARY KEY,
    purchase_id INTEGER NOT NULL REFERENCES stock_purchases(id),
    source_kind TEXT NOT NULL CHECK (source_kind IN ('pos_cash','external')),
    amount_minor INTEGER NOT NULL CHECK (amount_minor > 0),
    treasury_entry_id INTEGER NULL UNIQUE REFERENCES treasury_ledger_entries_v2(id)
);

INSERT INTO stock_purchase_payments_v2(
    purchase_id, source_kind, amount_minor, treasury_entry_id
)
SELECT purchase_id,
       CASE source_kind WHEN 'pos_component' THEN 'pos_cash' ELSE 'external' END,
       amount_minor,
       NULL
FROM stock_purchase_payments;

DROP TABLE stock_purchase_payments;
DROP TABLE treasury_ledger_entries;
DROP TABLE treasury_accounts;
ALTER TABLE treasury_ledger_entries_v2 RENAME TO treasury_ledger_entries;
ALTER TABLE stock_purchase_payments_v2 RENAME TO stock_purchase_payments;

CREATE INDEX treasury_ledger_time ON treasury_ledger_entries(created_at);
CREATE INDEX treasury_ledger_shift ON treasury_ledger_entries(shift_id);
CREATE INDEX treasury_ledger_purchase ON treasury_ledger_entries(purchase_id);
CREATE INDEX stock_purchase_payments_purchase ON stock_purchase_payments(purchase_id);

CREATE TRIGGER treasury_ledger_no_update
BEFORE UPDATE ON treasury_ledger_entries BEGIN
    SELECT RAISE(ABORT, 'treasury ledger is append-only');
END;

CREATE TRIGGER treasury_ledger_no_delete
BEFORE DELETE ON treasury_ledger_entries BEGIN
    SELECT RAISE(ABORT, 'treasury ledger is append-only');
END;

-- Counted cash is now recorded without an expected/variance pair.
DROP TRIGGER IF EXISTS shifts_closed_requires_expected_insert;
DROP TRIGGER IF EXISTS shifts_closed_requires_expected_update;
