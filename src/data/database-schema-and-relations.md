# 7aseb database schema and relations

Generated from the complete migration chain (`0001`–`0015`) in `src/data/migrations/`.
Mermaid shows primary/foreign keys and relationship cardinality; the tables below list every column.

```mermaid
erDiagram
    admin_recovery_codes {
        INTEGER id PK
        INTEGER user_id FK
        TEXT code_hash
        INTEGER created_at
        INTEGER used_at
    }
    app_meta {
        TEXT key PK
        TEXT value
    }
    audit_events {
        INTEGER id PK
        INTEGER actor_id FK
        TEXT action
        TEXT entity_type
        TEXT entity_id
        TEXT details_json
        INTEGER shift_id FK
        INTEGER created_at
    }
    auth_events {
        INTEGER id PK
        INTEGER user_id FK
        TEXT username_attempted
        TEXT event_type
        INTEGER occurred_at
        TEXT details_json
    }
    categories {
        INTEGER id PK
        TEXT name
        TEXT normalized_name
        INTEGER is_active
        INTEGER created_at
        INTEGER updated_at
    }
    debt_customers {
        INTEGER id PK
        INTEGER linked_user_id FK
        TEXT name
        TEXT normalized_name
        TEXT note
        INTEGER created_by FK
        INTEGER created_at
        INTEGER merged_into_id FK
    }
    debt_ledger_entries {
        INTEGER id PK
        INTEGER debt_id FK
        TEXT entry_type
        INTEGER amount_minor
        INTEGER balance_after_minor
        TEXT payment_method
        INTEGER cash_received_minor
        INTEGER change_minor
        INTEGER return_id FK
        INTEGER actor_id FK
        INTEGER shift_id FK
        INTEGER created_at
        TEXT client_operation_id
    }
    debts {
        INTEGER id PK
        INTEGER sale_id FK
        INTEGER customer_id FK
        TEXT customer_name_snapshot
        INTEGER principal_minor
        INTEGER initial_payment_minor
        INTEGER initial_outstanding_minor
        INTEGER outstanding_minor
        TEXT status
        INTEGER created_by FK
        INTEGER shift_id FK
        INTEGER created_at
        INTEGER due_at
        TEXT note
        TEXT client_operation_id
    }
    login_throttle {
        TEXT username PK
        INTEGER failed_count
        INTEGER locked_until
        INTEGER last_attempt_at
    }
    product_fts {
        TEXT search_text
    }
    product_identity_sequence {
        INTEGER singleton PK
        INTEGER last_id
    }
    product_images {
        INTEGER product_id PK FK
        TEXT mime_type
        BLOB bytes
        INTEGER width
        INTEGER height
        INTEGER updated_at
    }
    product_tombstones {
        INTEGER original_product_id PK
        TEXT sku
        TEXT barcode
        TEXT name
        INTEGER deleted_by FK
        INTEGER deleted_at
        TEXT reason
        INTEGER stock_at_deletion
        INTEGER deletion_movement_id FK
    }
    products {
        INTEGER id PK
        TEXT sku
        TEXT barcode
        TEXT name
        TEXT description
        INTEGER category_id FK
        INTEGER price_minor
        INTEGER discount_price_minor
        INTEGER cost_minor
        INTEGER stock_qty
        INTEGER reorder_level
        INTEGER is_active
        TEXT search_text
        INTEGER created_at
        INTEGER updated_at
    }
    receipt_counters {
        TEXT business_date PK
        TEXT counter_type PK
        INTEGER next_sequence
    }
    return_items {
        INTEGER id PK
        INTEGER return_id FK
        INTEGER sale_item_id FK
        INTEGER quantity
        INTEGER refund_amount_minor
        TEXT disposition
    }
    return_settlements {
        INTEGER id PK
        INTEGER return_id FK
        TEXT kind
        INTEGER amount_minor
        INTEGER debt_ledger_entry_id FK
    }
    returns {
        INTEGER id PK
        TEXT return_no
        INTEGER sale_id FK
        INTEGER shift_id FK
        INTEGER processed_by FK
        INTEGER approved_by FK
        TEXT approval_reason
        TEXT reason
        INTEGER total_minor
        TEXT payment_method
        TEXT note
        INTEGER created_at
    }
    sale_items {
        INTEGER id PK
        INTEGER sale_id FK
        INTEGER product_id FK
        INTEGER original_product_id
        TEXT name_snapshot
        TEXT sku_snapshot
        TEXT unit_snapshot
        INTEGER unit_price_minor
        INTEGER discount_minor
        INTEGER quantity
        INTEGER tax_minor
        INTEGER final_amount_minor
        INTEGER cost_snapshot_minor
        INTEGER refunded_quantity
        INTEGER refunded_amount_minor
        INTEGER offer_allocated_minor
    }
    sales {
        INTEGER id PK
        TEXT receipt_no
        INTEGER shift_id FK
        INTEGER cashier_id FK
        INTEGER subtotal_minor
        INTEGER discount_total_minor
        INTEGER tax_total_minor
        INTEGER total_minor
        TEXT payment_method
        INTEGER cash_received_minor
        INTEGER change_minor
        TEXT status
        INTEGER return_window_days
        INTEGER return_deadline_at
        INTEGER tax_rate_bps
        INTEGER tax_inclusive
        INTEGER created_at
        INTEGER offer_discount_minor
        TEXT offer_note
        INTEGER offered_by_user_id FK
    }
    settings {
        TEXT key PK
        TEXT value
        INTEGER updated_at
        INTEGER updated_by FK
    }
    shifts {
        INTEGER id PK
        INTEGER user_id FK
        INTEGER started_at
        INTEGER ended_at
        INTEGER is_open
        INTEGER opening_float_minor
        INTEGER counted_cash_minor
        INTEGER expected_cash_minor
        INTEGER variance_minor
        TEXT close_note
        TEXT end_reason
        INTEGER ended_by_user_id FK
        INTEGER last_activity_at
        INTEGER opening_cash_snapshot_minor
    }
    stock_authorization_keys {
        INTEGER id PK
        TEXT public_selector
        TEXT code_hash
        INTEGER cashier_id FK
        INTEGER issued_by_user_id FK
        INTEGER created_at
        INTEGER expires_at
        INTEGER used_at
        INTEGER used_shift_id FK
        INTEGER revoked_at
        INTEGER revoked_by FK
        TEXT revoke_reason
        INTEGER max_uses
        INTEGER used_count
    }
    stock_key_usage_lines {
        INTEGER id PK
        INTEGER key_id FK
        INTEGER stock_movement_id FK
        INTEGER product_id FK
        INTEGER original_product_id
        TEXT product_name_snapshot
        TEXT product_sku_snapshot
        INTEGER quantity
        INTEGER balance_before
        INTEGER balance_after
        INTEGER created_at
        TEXT use_batch
    }
    stock_movements {
        INTEGER id PK
        INTEGER product_id FK
        INTEGER original_product_id
        TEXT product_name_snapshot
        TEXT product_sku_snapshot
        INTEGER delta
        INTEGER balance_after
        TEXT movement_type
        INTEGER sale_id FK
        INTEGER return_id FK
        INTEGER actor_id FK
        TEXT reason
        INTEGER created_at
    }
    stock_purchase_lines {
        INTEGER id PK
        INTEGER purchase_id FK
        INTEGER product_id FK
        INTEGER original_product_id
        TEXT product_name_snapshot
        TEXT product_sku_snapshot
        INTEGER quantity
        INTEGER unit_cost_minor
        INTEGER total_cost_minor
        INTEGER stock_movement_id FK
    }
    stock_purchase_payments {
        INTEGER id PK
        INTEGER purchase_id FK
        TEXT source_kind
        INTEGER amount_minor
        INTEGER treasury_entry_id FK
    }
    stock_purchases {
        INTEGER id PK
        INTEGER total_cost_minor
        TEXT supplier_reference
        TEXT note
        INTEGER actor_id FK
        INTEGER shift_id FK
        INTEGER key_id FK
        TEXT use_batch
        INTEGER created_at
    }
    treasury_ledger_entries {
        INTEGER id PK
        INTEGER delta_minor
        INTEGER balance_after_minor
        TEXT entry_type
        INTEGER shift_id FK
        INTEGER actor_id FK
        INTEGER sale_id FK
        INTEGER return_id FK
        INTEGER debt_entry_id FK
        INTEGER purchase_id FK
        TEXT reason
        INTEGER created_at
    }
    users {
        INTEGER id PK
        TEXT username
        TEXT display_name
        TEXT password_hash
        TEXT role
        INTEGER is_active
        INTEGER must_change_password
        INTEGER created_at
        INTEGER updated_at
        INTEGER password_changed_at
        INTEGER created_by FK
        INTEGER last_login_at
    }
    users ||--o| admin_recovery_codes : "user_id->id"
    shifts o|--o{ audit_events : "shift_id->id"
    users o|--o{ audit_events : "actor_id->id"
    users o|--o{ auth_events : "user_id->id"
    debt_customers o|--o{ debt_customers : "merged_into_id->id"
    users ||--o{ debt_customers : "created_by->id"
    users o|--o| debt_customers : "linked_user_id->id"
    shifts ||--o{ debt_ledger_entries : "shift_id->id"
    users ||--o{ debt_ledger_entries : "actor_id->id"
    returns o|--o| debt_ledger_entries : "return_id->id"
    debts ||--o| debt_ledger_entries : "debt_id->id"
    shifts ||--o{ debts : "shift_id->id"
    users ||--o{ debts : "created_by->id"
    debt_customers ||--o{ debts : "customer_id->id"
    sales ||--o| debts : "sale_id->id"
    products ||--o| product_images : "product_id->id"
    stock_movements o|--o| product_tombstones : "deletion_movement_id->id"
    users ||--o{ product_tombstones : "deleted_by->id"
    categories o|--o{ products : "category_id->id"
    sale_items ||--o{ return_items : "sale_item_id->id"
    returns ||--o{ return_items : "return_id->id"
    debt_ledger_entries o|--o| return_settlements : "debt_ledger_entry_id->id"
    returns ||--o{ return_settlements : "return_id->id"
    users o|--o{ returns : "approved_by->id"
    users ||--o{ returns : "processed_by->id"
    shifts ||--o{ returns : "shift_id->id"
    sales ||--o{ returns : "sale_id->id"
    products o|--o{ sale_items : "product_id->id"
    sales ||--o{ sale_items : "sale_id->id"
    users o|--o{ sales : "offered_by_user_id->id"
    users ||--o{ sales : "cashier_id->id"
    shifts ||--o{ sales : "shift_id->id"
    users o|--o{ settings : "updated_by->id"
    users o|--o{ shifts : "ended_by_user_id->id"
    users ||--o{ shifts : "user_id->id"
    users o|--o{ stock_authorization_keys : "revoked_by->id"
    shifts o|--o{ stock_authorization_keys : "used_shift_id->id"
    users ||--o{ stock_authorization_keys : "issued_by_user_id->id"
    users ||--o{ stock_authorization_keys : "cashier_id->id"
    products o|--o{ stock_key_usage_lines : "product_id->id"
    stock_movements ||--o| stock_key_usage_lines : "stock_movement_id->id"
    stock_authorization_keys ||--o{ stock_key_usage_lines : "key_id->id"
    users ||--o{ stock_movements : "actor_id->id"
    returns o|--o{ stock_movements : "return_id->id"
    sales o|--o{ stock_movements : "sale_id->id"
    products o|--o{ stock_movements : "product_id->id"
    stock_movements ||--o| stock_purchase_lines : "stock_movement_id->id"
    products o|--o{ stock_purchase_lines : "product_id->id"
    stock_purchases ||--o{ stock_purchase_lines : "purchase_id->id"
    treasury_ledger_entries o|--o| stock_purchase_payments : "treasury_entry_id->id"
    stock_purchases ||--o{ stock_purchase_payments : "purchase_id->id"
    stock_authorization_keys o|--o{ stock_purchases : "key_id->id"
    shifts o|--o{ stock_purchases : "shift_id->id"
    users ||--o{ stock_purchases : "actor_id->id"
    stock_purchases o|--o{ treasury_ledger_entries : "purchase_id->id"
    debt_ledger_entries o|--o{ treasury_ledger_entries : "debt_entry_id->id"
    returns o|--o{ treasury_ledger_entries : "return_id->id"
    sales o|--o{ treasury_ledger_entries : "sale_id->id"
    users o|--o{ treasury_ledger_entries : "actor_id->id"
    shifts o|--o{ treasury_ledger_entries : "shift_id->id"
    users o|--o{ users : "created_by->id"
```

## Tables and columns

### `admin_recovery_codes`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `id` | INTEGER | PK | yes |  |  |
| `user_id` | INTEGER | FK | no |  | users.id |
| `code_hash` | TEXT |  | no |  |  |
| `created_at` | INTEGER |  | no |  |  |
| `used_at` | INTEGER |  | yes |  |  |

### `app_meta`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `key` | TEXT | PK | yes |  |  |
| `value` | TEXT |  | no |  |  |

### `audit_events`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `id` | INTEGER | PK | yes |  |  |
| `actor_id` | INTEGER | FK | yes |  | users.id |
| `action` | TEXT |  | no |  |  |
| `entity_type` | TEXT |  | no |  |  |
| `entity_id` | TEXT |  | yes |  |  |
| `details_json` | TEXT |  | yes |  |  |
| `shift_id` | INTEGER | FK | yes |  | shifts.id |
| `created_at` | INTEGER |  | no |  |  |

### `auth_events`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `id` | INTEGER | PK | yes |  |  |
| `user_id` | INTEGER | FK | yes |  | users.id |
| `username_attempted` | TEXT |  | yes |  |  |
| `event_type` | TEXT |  | no |  |  |
| `occurred_at` | INTEGER |  | no |  |  |
| `details_json` | TEXT |  | yes |  |  |

### `categories`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `id` | INTEGER | PK | yes |  |  |
| `name` | TEXT |  | no |  |  |
| `normalized_name` | TEXT |  | no |  |  |
| `is_active` | INTEGER |  | no | 1 |  |
| `created_at` | INTEGER |  | no |  |  |
| `updated_at` | INTEGER |  | no |  |  |

### `debt_customers`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `id` | INTEGER | PK | yes |  |  |
| `linked_user_id` | INTEGER | FK | yes |  | users.id |
| `name` | TEXT |  | no |  |  |
| `normalized_name` | TEXT |  | no |  |  |
| `note` | TEXT |  | yes |  |  |
| `created_by` | INTEGER | FK | no |  | users.id |
| `created_at` | INTEGER |  | no |  |  |
| `merged_into_id` | INTEGER | FK | yes |  | debt_customers.id |

### `debt_ledger_entries`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `id` | INTEGER | PK | yes |  |  |
| `debt_id` | INTEGER | FK | no |  | debts.id |
| `entry_type` | TEXT |  | no |  |  |
| `amount_minor` | INTEGER |  | no |  |  |
| `balance_after_minor` | INTEGER |  | no |  |  |
| `payment_method` | TEXT |  | yes |  |  |
| `cash_received_minor` | INTEGER |  | yes |  |  |
| `change_minor` | INTEGER |  | yes |  |  |
| `return_id` | INTEGER | FK | yes |  | returns.id |
| `actor_id` | INTEGER | FK | no |  | users.id |
| `shift_id` | INTEGER | FK | no |  | shifts.id |
| `created_at` | INTEGER |  | no |  |  |
| `client_operation_id` | TEXT |  | yes |  |  |

### `debts`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `id` | INTEGER | PK | yes |  |  |
| `sale_id` | INTEGER | FK | no |  | sales.id |
| `customer_id` | INTEGER | FK | no |  | debt_customers.id |
| `customer_name_snapshot` | TEXT |  | no |  |  |
| `principal_minor` | INTEGER |  | no |  |  |
| `initial_payment_minor` | INTEGER |  | no | 0 |  |
| `initial_outstanding_minor` | INTEGER |  | no |  |  |
| `outstanding_minor` | INTEGER |  | no |  |  |
| `status` | TEXT |  | no |  |  |
| `created_by` | INTEGER | FK | no |  | users.id |
| `shift_id` | INTEGER | FK | no |  | shifts.id |
| `created_at` | INTEGER |  | no |  |  |
| `due_at` | INTEGER |  | yes |  |  |
| `note` | TEXT |  | yes |  |  |
| `client_operation_id` | TEXT |  | no |  |  |

### `login_throttle`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `username` | TEXT | PK | yes |  |  |
| `failed_count` | INTEGER |  | no | 0 |  |
| `locked_until` | INTEGER |  | yes |  |  |
| `last_attempt_at` | INTEGER |  | no |  |  |

### `product_fts`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `search_text` | TEXT |  | yes |  |  |

### `product_identity_sequence`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `singleton` | INTEGER | PK | yes |  |  |
| `last_id` | INTEGER |  | no |  |  |

### `product_images`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `product_id` | INTEGER | PK | yes |  | products.id |
| `mime_type` | TEXT |  | no |  |  |
| `bytes` | BLOB |  | no |  |  |
| `width` | INTEGER |  | no |  |  |
| `height` | INTEGER |  | no |  |  |
| `updated_at` | INTEGER |  | no |  |  |

### `product_tombstones`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `original_product_id` | INTEGER | PK | yes |  |  |
| `sku` | TEXT |  | no |  |  |
| `barcode` | TEXT |  | yes |  |  |
| `name` | TEXT |  | no |  |  |
| `deleted_by` | INTEGER | FK | no |  | users.id |
| `deleted_at` | INTEGER |  | no |  |  |
| `reason` | TEXT |  | no |  |  |
| `stock_at_deletion` | INTEGER |  | no |  |  |
| `deletion_movement_id` | INTEGER | FK | yes |  | stock_movements.id |

### `products`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `id` | INTEGER | PK | yes |  |  |
| `sku` | TEXT |  | no |  |  |
| `barcode` | TEXT |  | yes |  |  |
| `name` | TEXT |  | no |  |  |
| `description` | TEXT |  | no | '' |  |
| `category_id` | INTEGER | FK | yes |  | categories.id |
| `price_minor` | INTEGER |  | no |  |  |
| `discount_price_minor` | INTEGER |  | yes |  |  |
| `cost_minor` | INTEGER |  | no | 0 |  |
| `stock_qty` | INTEGER |  | no | 0 |  |
| `reorder_level` | INTEGER |  | no | 0 |  |
| `is_active` | INTEGER |  | no | 1 |  |
| `search_text` | TEXT |  | no | '' |  |
| `created_at` | INTEGER |  | no |  |  |
| `updated_at` | INTEGER |  | no |  |  |

### `receipt_counters`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `business_date` | TEXT | PK | no |  |  |
| `counter_type` | TEXT | PK | no |  |  |
| `next_sequence` | INTEGER |  | no | 1 |  |

### `return_items`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `id` | INTEGER | PK | yes |  |  |
| `return_id` | INTEGER | FK | no |  | returns.id |
| `sale_item_id` | INTEGER | FK | no |  | sale_items.id |
| `quantity` | INTEGER |  | no |  |  |
| `refund_amount_minor` | INTEGER |  | no |  |  |
| `disposition` | TEXT |  | no | 'sellable' |  |

### `return_settlements`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `id` | INTEGER | PK | yes |  |  |
| `return_id` | INTEGER | FK | no |  | returns.id |
| `kind` | TEXT |  | no |  |  |
| `amount_minor` | INTEGER |  | no |  |  |
| `debt_ledger_entry_id` | INTEGER | FK | yes |  | debt_ledger_entries.id |

### `returns`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `id` | INTEGER | PK | yes |  |  |
| `return_no` | TEXT |  | no |  |  |
| `sale_id` | INTEGER | FK | no |  | sales.id |
| `shift_id` | INTEGER | FK | no |  | shifts.id |
| `processed_by` | INTEGER | FK | no |  | users.id |
| `approved_by` | INTEGER | FK | yes |  | users.id |
| `approval_reason` | TEXT |  | yes |  |  |
| `reason` | TEXT |  | no |  |  |
| `total_minor` | INTEGER |  | no |  |  |
| `payment_method` | TEXT |  | no |  |  |
| `note` | TEXT |  | yes |  |  |
| `created_at` | INTEGER |  | no |  |  |

### `sale_items`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `id` | INTEGER | PK | yes |  |  |
| `sale_id` | INTEGER | FK | no |  | sales.id |
| `product_id` | INTEGER | FK | yes |  | products.id |
| `original_product_id` | INTEGER |  | no |  |  |
| `name_snapshot` | TEXT |  | no |  |  |
| `sku_snapshot` | TEXT |  | no |  |  |
| `unit_snapshot` | TEXT |  | no |  |  |
| `unit_price_minor` | INTEGER |  | no |  |  |
| `discount_minor` | INTEGER |  | no | 0 |  |
| `quantity` | INTEGER |  | no |  |  |
| `tax_minor` | INTEGER |  | no | 0 |  |
| `final_amount_minor` | INTEGER |  | no |  |  |
| `cost_snapshot_minor` | INTEGER |  | no | 0 |  |
| `refunded_quantity` | INTEGER |  | no | 0 |  |
| `refunded_amount_minor` | INTEGER |  | no | 0 |  |
| `offer_allocated_minor` | INTEGER |  | no | 0 |  |

### `sales`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `id` | INTEGER | PK | yes |  |  |
| `receipt_no` | TEXT |  | no |  |  |
| `shift_id` | INTEGER | FK | no |  | shifts.id |
| `cashier_id` | INTEGER | FK | no |  | users.id |
| `subtotal_minor` | INTEGER |  | no |  |  |
| `discount_total_minor` | INTEGER |  | no | 0 |  |
| `tax_total_minor` | INTEGER |  | no | 0 |  |
| `total_minor` | INTEGER |  | no |  |  |
| `payment_method` | TEXT |  | no |  |  |
| `cash_received_minor` | INTEGER |  | yes |  |  |
| `change_minor` | INTEGER |  | yes |  |  |
| `status` | TEXT |  | no |  |  |
| `return_window_days` | INTEGER |  | no |  |  |
| `return_deadline_at` | INTEGER |  | yes |  |  |
| `tax_rate_bps` | INTEGER |  | no | 0 |  |
| `tax_inclusive` | INTEGER |  | no | 1 |  |
| `created_at` | INTEGER |  | no |  |  |
| `offer_discount_minor` | INTEGER |  | no | 0 |  |
| `offer_note` | TEXT |  | yes |  |  |
| `offered_by_user_id` | INTEGER | FK | yes |  | users.id |

### `settings`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `key` | TEXT | PK | yes |  |  |
| `value` | TEXT |  | no |  |  |
| `updated_at` | INTEGER |  | no |  |  |
| `updated_by` | INTEGER | FK | yes |  | users.id |

### `shifts`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `id` | INTEGER | PK | yes |  |  |
| `user_id` | INTEGER | FK | no |  | users.id |
| `started_at` | INTEGER |  | no |  |  |
| `ended_at` | INTEGER |  | yes |  |  |
| `is_open` | INTEGER |  | no | 1 |  |
| `opening_float_minor` | INTEGER |  | no | 0 |  |
| `counted_cash_minor` | INTEGER |  | yes |  |  |
| `expected_cash_minor` | INTEGER |  | yes |  |  |
| `variance_minor` | INTEGER |  | yes |  |  |
| `close_note` | TEXT |  | yes |  |  |
| `end_reason` | TEXT |  | yes |  |  |
| `ended_by_user_id` | INTEGER | FK | yes |  | users.id |
| `last_activity_at` | INTEGER |  | yes |  |  |
| `opening_cash_snapshot_minor` | INTEGER |  | no | 0 |  |

### `stock_authorization_keys`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `id` | INTEGER | PK | yes |  |  |
| `public_selector` | TEXT |  | no |  |  |
| `code_hash` | TEXT |  | no |  |  |
| `cashier_id` | INTEGER | FK | no |  | users.id |
| `issued_by_user_id` | INTEGER | FK | no |  | users.id |
| `created_at` | INTEGER |  | no |  |  |
| `expires_at` | INTEGER |  | no |  |  |
| `used_at` | INTEGER |  | yes |  |  |
| `used_shift_id` | INTEGER | FK | yes |  | shifts.id |
| `revoked_at` | INTEGER |  | yes |  |  |
| `revoked_by` | INTEGER | FK | yes |  | users.id |
| `revoke_reason` | TEXT |  | yes |  |  |
| `max_uses` | INTEGER |  | no | 1 |  |
| `used_count` | INTEGER |  | no | 0 |  |

### `stock_key_usage_lines`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `id` | INTEGER | PK | yes |  |  |
| `key_id` | INTEGER | FK | no |  | stock_authorization_keys.id |
| `stock_movement_id` | INTEGER | FK | no |  | stock_movements.id |
| `product_id` | INTEGER | FK | yes |  | products.id |
| `original_product_id` | INTEGER |  | no |  |  |
| `product_name_snapshot` | TEXT |  | no |  |  |
| `product_sku_snapshot` | TEXT |  | no |  |  |
| `quantity` | INTEGER |  | no |  |  |
| `balance_before` | INTEGER |  | no |  |  |
| `balance_after` | INTEGER |  | no |  |  |
| `created_at` | INTEGER |  | no |  |  |
| `use_batch` | TEXT |  | no | '' |  |

### `stock_movements`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `id` | INTEGER | PK | yes |  |  |
| `product_id` | INTEGER | FK | yes |  | products.id |
| `original_product_id` | INTEGER |  | no |  |  |
| `product_name_snapshot` | TEXT |  | no |  |  |
| `product_sku_snapshot` | TEXT |  | no |  |  |
| `delta` | INTEGER |  | no |  |  |
| `balance_after` | INTEGER |  | no |  |  |
| `movement_type` | TEXT |  | no |  |  |
| `sale_id` | INTEGER | FK | yes |  | sales.id |
| `return_id` | INTEGER | FK | yes |  | returns.id |
| `actor_id` | INTEGER | FK | no |  | users.id |
| `reason` | TEXT |  | yes |  |  |
| `created_at` | INTEGER |  | no |  |  |

### `stock_purchase_lines`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `id` | INTEGER | PK | yes |  |  |
| `purchase_id` | INTEGER | FK | no |  | stock_purchases.id |
| `product_id` | INTEGER | FK | yes |  | products.id |
| `original_product_id` | INTEGER |  | no |  |  |
| `product_name_snapshot` | TEXT |  | no |  |  |
| `product_sku_snapshot` | TEXT |  | no |  |  |
| `quantity` | INTEGER |  | no |  |  |
| `unit_cost_minor` | INTEGER |  | no |  |  |
| `total_cost_minor` | INTEGER |  | no |  |  |
| `stock_movement_id` | INTEGER | FK | no |  | stock_movements.id |

### `stock_purchase_payments`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `id` | INTEGER | PK | yes |  |  |
| `purchase_id` | INTEGER | FK | no |  | stock_purchases.id |
| `source_kind` | TEXT |  | no |  |  |
| `amount_minor` | INTEGER |  | no |  |  |
| `treasury_entry_id` | INTEGER | FK | yes |  | treasury_ledger_entries.id |

### `stock_purchases`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `id` | INTEGER | PK | yes |  |  |
| `total_cost_minor` | INTEGER |  | no |  |  |
| `supplier_reference` | TEXT |  | yes |  |  |
| `note` | TEXT |  | yes |  |  |
| `actor_id` | INTEGER | FK | no |  | users.id |
| `shift_id` | INTEGER | FK | yes |  | shifts.id |
| `key_id` | INTEGER | FK | yes |  | stock_authorization_keys.id |
| `use_batch` | TEXT |  | yes |  |  |
| `created_at` | INTEGER |  | no |  |  |

### `treasury_ledger_entries`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `id` | INTEGER | PK | yes |  |  |
| `delta_minor` | INTEGER |  | no |  |  |
| `balance_after_minor` | INTEGER |  | no |  |  |
| `entry_type` | TEXT |  | no |  |  |
| `shift_id` | INTEGER | FK | yes |  | shifts.id |
| `actor_id` | INTEGER | FK | yes |  | users.id |
| `sale_id` | INTEGER | FK | yes |  | sales.id |
| `return_id` | INTEGER | FK | yes |  | returns.id |
| `debt_entry_id` | INTEGER | FK | yes |  | debt_ledger_entries.id |
| `purchase_id` | INTEGER | FK | yes |  | stock_purchases.id |
| `reason` | TEXT |  | yes |  |  |
| `created_at` | INTEGER |  | no |  |  |

### `users`

| Column | Type | Key | Nullable | Default | References |
|---|---|---|---|---|---|
| `id` | INTEGER | PK | yes |  |  |
| `username` | TEXT |  | no |  |  |
| `display_name` | TEXT |  | no |  |  |
| `password_hash` | TEXT |  | no |  |  |
| `role` | TEXT |  | no |  |  |
| `is_active` | INTEGER |  | no | 1 |  |
| `must_change_password` | INTEGER |  | no | 0 |  |
| `created_at` | INTEGER |  | no |  |  |
| `updated_at` | INTEGER |  | no |  |  |
| `password_changed_at` | INTEGER |  | yes |  |  |
| `created_by` | INTEGER | FK | yes |  | users.id |
| `last_login_at` | INTEGER |  | yes |  |  |

## Relationship summary

| Child table | Column | Parent table | Parent column | Nullable |
|---|---|---|---|---|
| `admin_recovery_codes` | `user_id` | `users` | `id` | no |
| `audit_events` | `shift_id` | `shifts` | `id` | yes |
| `audit_events` | `actor_id` | `users` | `id` | yes |
| `auth_events` | `user_id` | `users` | `id` | yes |
| `debt_customers` | `merged_into_id` | `debt_customers` | `id` | yes |
| `debt_customers` | `created_by` | `users` | `id` | no |
| `debt_customers` | `linked_user_id` | `users` | `id` | yes |
| `debt_ledger_entries` | `shift_id` | `shifts` | `id` | no |
| `debt_ledger_entries` | `actor_id` | `users` | `id` | no |
| `debt_ledger_entries` | `return_id` | `returns` | `id` | yes |
| `debt_ledger_entries` | `debt_id` | `debts` | `id` | no |
| `debts` | `shift_id` | `shifts` | `id` | no |
| `debts` | `created_by` | `users` | `id` | no |
| `debts` | `customer_id` | `debt_customers` | `id` | no |
| `debts` | `sale_id` | `sales` | `id` | no |
| `product_images` | `product_id` | `products` | `id` | no |
| `product_tombstones` | `deletion_movement_id` | `stock_movements` | `id` | yes |
| `product_tombstones` | `deleted_by` | `users` | `id` | no |
| `products` | `category_id` | `categories` | `id` | yes |
| `return_items` | `sale_item_id` | `sale_items` | `id` | no |
| `return_items` | `return_id` | `returns` | `id` | no |
| `return_settlements` | `debt_ledger_entry_id` | `debt_ledger_entries` | `id` | yes |
| `return_settlements` | `return_id` | `returns` | `id` | no |
| `returns` | `approved_by` | `users` | `id` | yes |
| `returns` | `processed_by` | `users` | `id` | no |
| `returns` | `shift_id` | `shifts` | `id` | no |
| `returns` | `sale_id` | `sales` | `id` | no |
| `sale_items` | `product_id` | `products` | `id` | yes |
| `sale_items` | `sale_id` | `sales` | `id` | no |
| `sales` | `offered_by_user_id` | `users` | `id` | yes |
| `sales` | `cashier_id` | `users` | `id` | no |
| `sales` | `shift_id` | `shifts` | `id` | no |
| `settings` | `updated_by` | `users` | `id` | yes |
| `shifts` | `ended_by_user_id` | `users` | `id` | yes |
| `shifts` | `user_id` | `users` | `id` | no |
| `stock_authorization_keys` | `revoked_by` | `users` | `id` | yes |
| `stock_authorization_keys` | `used_shift_id` | `shifts` | `id` | yes |
| `stock_authorization_keys` | `issued_by_user_id` | `users` | `id` | no |
| `stock_authorization_keys` | `cashier_id` | `users` | `id` | no |
| `stock_key_usage_lines` | `product_id` | `products` | `id` | yes |
| `stock_key_usage_lines` | `stock_movement_id` | `stock_movements` | `id` | no |
| `stock_key_usage_lines` | `key_id` | `stock_authorization_keys` | `id` | no |
| `stock_movements` | `actor_id` | `users` | `id` | no |
| `stock_movements` | `return_id` | `returns` | `id` | yes |
| `stock_movements` | `sale_id` | `sales` | `id` | yes |
| `stock_movements` | `product_id` | `products` | `id` | yes |
| `stock_purchase_lines` | `stock_movement_id` | `stock_movements` | `id` | no |
| `stock_purchase_lines` | `product_id` | `products` | `id` | yes |
| `stock_purchase_lines` | `purchase_id` | `stock_purchases` | `id` | no |
| `stock_purchase_payments` | `treasury_entry_id` | `treasury_ledger_entries` | `id` | yes |
| `stock_purchase_payments` | `purchase_id` | `stock_purchases` | `id` | no |
| `stock_purchases` | `key_id` | `stock_authorization_keys` | `id` | yes |
| `stock_purchases` | `shift_id` | `shifts` | `id` | yes |
| `stock_purchases` | `actor_id` | `users` | `id` | no |
| `treasury_ledger_entries` | `purchase_id` | `stock_purchases` | `id` | yes |
| `treasury_ledger_entries` | `debt_entry_id` | `debt_ledger_entries` | `id` | yes |
| `treasury_ledger_entries` | `return_id` | `returns` | `id` | yes |
| `treasury_ledger_entries` | `sale_id` | `sales` | `id` | yes |
| `treasury_ledger_entries` | `actor_id` | `users` | `id` | yes |
| `treasury_ledger_entries` | `shift_id` | `shifts` | `id` | yes |
| `users` | `created_by` | `users` | `id` | yes |

## Notes

- `product_fts` is an FTS5 virtual table; its shadow tables are engine-managed and omitted from the diagram.
- `sales`, `sale_items`, `returns`, `return_items`, `stock_movements`, `audit_events`, `auth_events`, `debts`, `debt_ledger_entries`, `return_settlements`, `treasury_ledger_entries`, `stock_purchases`, `stock_purchase_lines`, `stock_purchase_payments`, and `stock_key_usage_lines` are protected as append-only or immutable by triggers where documented.
- `products.stock_qty` caches `SUM(stock_movements.delta)`; reconciliation is an explicit repair path.
- `debts.outstanding_minor` caches the latest `debt_ledger_entries.balance_after_minor`.
- The treasury balance is derived from the latest `treasury_ledger_entries.balance_after_minor`; there is no balance projection table.
- `product_identity_sequence` and `product_tombstones` prevent reuse of deleted product IDs, SKUs, and barcodes.
- `schema_migrations` records the applied migration versions.
