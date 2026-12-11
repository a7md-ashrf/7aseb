use std::collections::HashMap;

use rusqlite::{params, params_from_iter, Connection, OptionalExtension};

use crate::domain::errors::{AppError, AppResult};
use crate::domain::product::{Product, ProductEdit, ProductImage};
use crate::domain::text::{fts_query, normalize_search};

const PRODUCT_COLUMNS: &str = "p.id, p.sku, p.barcode, p.name, p.description, p.category_id,
    c.name, p.price_minor, p.discount_price_minor, p.cost_minor, p.stock_qty,
    p.reorder_level, p.is_active,
    EXISTS(SELECT 1 FROM product_images i WHERE i.product_id = p.id),
    p.created_at, p.updated_at";

fn map_product(row: &rusqlite::Row<'_>) -> rusqlite::Result<Product> {
    Ok(Product {
        id: row.get(0)?,
        sku: row.get(1)?,
        barcode: row.get(2)?,
        name: row.get(3)?,
        description: row.get(4)?,
        category_id: row.get(5)?,
        category_name: row.get(6)?,
        price_minor: row.get(7)?,
        discount_price_minor: row.get(8)?,
        cost_minor: row.get(9)?,
        stock_qty: row.get(10)?,
        reorder_level: row.get(11)?,
        is_active: row.get::<_, i64>(12)? == 1,
        has_image: row.get::<_, i64>(13)? == 1,
        image_data_url: None,
        created_at: row.get(14)?,
        updated_at: row.get(15)?,
    })
}

fn base_select() -> String {
    format!(
        "SELECT {PRODUCT_COLUMNS} FROM products p
         LEFT JOIN categories c ON c.id = p.category_id"
    )
}

pub fn find(conn: &Connection, id: i64) -> AppResult<Option<Product>> {
    let sql = format!("{} WHERE p.id = ?1", base_select());
    conn.query_row(&sql, [id], map_product)
        .optional()
        .map_err(AppError::from)
}

pub fn find_by_sku(conn: &Connection, sku: &str) -> AppResult<Option<Product>> {
    let sql = format!("{} WHERE p.sku = ?1", base_select());
    conn.query_row(&sql, [sku], map_product)
        .optional()
        .map_err(AppError::from)
}

pub fn find_by_barcode(conn: &Connection, barcode: &str) -> AppResult<Option<Product>> {
    let sql = format!("{} WHERE p.barcode = ?1", base_select());
    conn.query_row(&sql, [barcode], map_product)
        .optional()
        .map_err(AppError::from)
}

#[derive(Debug, Clone, Default)]
pub struct ProductFilter {
    pub query: String,
    pub category_id: Option<i64>,
    pub only_active: bool,
    pub low_stock: bool,
    pub limit: i64,
    pub offset: i64,
}

pub fn list(conn: &Connection, filter: &ProductFilter) -> AppResult<Vec<Product>> {
    let mut sql = base_select();
    let mut conditions = Vec::new();
    let mut args: Vec<rusqlite::types::Value> = Vec::new();

    if filter.only_active {
        conditions.push("p.is_active = 1".to_string());
    }
    if let Some(category_id) = filter.category_id {
        conditions.push(format!("p.category_id = ?{}", args.len() + 1));
        args.push(category_id.into());
    }
    let normalized = normalize_search(&filter.query);
    if !normalized.is_empty() {
        conditions.push(format!(
            "(p.search_text LIKE ?{0} ESCAPE '\\' OR p.name LIKE ?{0} ESCAPE '\\')",
            args.len() + 1
        ));
        args.push(crate::domain::text::like_contains(&normalized).into());
    }
    if filter.low_stock {
        conditions.push("p.is_active = 1 AND p.stock_qty <= p.reorder_level".to_string());
    }
    if !conditions.is_empty() {
        sql.push_str(" WHERE ");
        sql.push_str(&conditions.join(" AND "));
    }
    sql.push_str(" ORDER BY p.is_active DESC, p.name");
    if filter.limit > 0 {
        sql.push_str(" LIMIT ?");
        args.push(filter.limit.clamp(1, 1000).into());
        sql.push_str(&format!(" OFFSET ?{}", args.len() + 1));
        args.push(filter.offset.max(0).into());
    }

    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let rows = stmt
        .query_map(params_from_iter(args.iter()), map_product)
        .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}

pub fn count(conn: &Connection, only_active: bool) -> AppResult<i64> {
    let sql = if only_active {
        "SELECT COUNT(*) FROM products WHERE is_active = 1"
    } else {
        "SELECT COUNT(*) FROM products"
    };
    conn.query_row(sql, [], |row| row.get(0))
        .map_err(AppError::from)
}

/// Cashier search: exact barcode/SKU first, then FTS, then LIKE fallback.
pub fn search_for_sale(conn: &Connection, query: &str, limit: i64) -> AppResult<Vec<Product>> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let limit = limit.clamp(1, 20);

    if let Some(product) = find_by_barcode(conn, trimmed)? {
        if product.is_active {
            return Ok(vec![product]);
        }
    }
    if let Some(product) = find_by_sku(conn, &trimmed.to_uppercase())? {
        if product.is_active {
            return Ok(vec![product]);
        }
    }
    if let Some(product) = find_by_sku(conn, trimmed)? {
        if product.is_active {
            return Ok(vec![product]);
        }
    }

    let normalized = normalize_search(trimmed);
    if normalized.chars().count() >= 3 {
        let sql = format!(
            "{base} JOIN product_fts f ON f.rowid = p.id
             WHERE product_fts MATCH ?1 AND p.is_active = 1
             ORDER BY (p.stock_qty > 0) DESC, bm25(product_fts), p.name
             LIMIT ?2",
            base = base_select()
        );
        let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
        let rows = stmt
            .query_map(params![fts_query(&normalized), limit], map_product)
            .map_err(AppError::from)?;
        let results = rows
            .collect::<Result<Vec<_>, _>>()
            .map_err(AppError::from)?;
        if !results.is_empty() {
            return Ok(results);
        }
    }

    let sql = format!(
        "{base} WHERE p.is_active = 1 AND p.search_text LIKE ?1 ESCAPE '\\'
         ORDER BY (p.stock_qty > 0) DESC, (p.name LIKE ?2 ESCAPE '\\') DESC, p.name
         LIMIT ?3",
        base = base_select()
    );
    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let rows = stmt
        .query_map(
            params![
                crate::domain::text::like_contains(&normalized),
                format!(
                    "{}%",
                    normalized
                        .replace('\\', "\\\\")
                        .replace('%', "\\%")
                        .replace('_', "\\_")
                ),
                limit
            ],
            map_product,
        )
        .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}

pub fn exists_sku(conn: &Connection, sku: &str, except_id: Option<i64>) -> AppResult<bool> {
    let current: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM products WHERE sku = ?1 AND (?2 IS NULL OR id <> ?2)",
            params![sku, except_id],
            |row| row.get(0),
        )
        .map_err(AppError::from)?;
    let historical: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM product_tombstones WHERE sku = ?1",
            [sku],
            |row| row.get(0),
        )
        .map_err(AppError::from)?;
    Ok(current + historical > 0)
}

pub fn exists_barcode(conn: &Connection, barcode: &str, except_id: Option<i64>) -> AppResult<bool> {
    let current: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM products WHERE barcode = ?1 AND (?2 IS NULL OR id <> ?2)",
            params![barcode, except_id],
            |row| row.get(0),
        )
        .map_err(AppError::from)?;
    let historical: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM product_tombstones WHERE barcode = ?1",
            [barcode],
            |row| row.get(0),
        )
        .map_err(AppError::from)?;
    Ok(current + historical > 0)
}

pub fn next_product_id(conn: &Connection) -> AppResult<i64> {
    conn.query_row(
        "UPDATE product_identity_sequence
         SET last_id = MAX(
             last_id + 1,
             (SELECT COALESCE(MAX(id), 0) + 1 FROM products),
             (SELECT COALESCE(MAX(original_product_id), 0) + 1 FROM product_tombstones)
         )
         WHERE singleton = 1 RETURNING last_id",
        [],
        |row| row.get(0),
    )
    .map_err(AppError::from)
}

pub fn next_sku(conn: &Connection) -> AppResult<String> {
    let last_id: i64 = conn
        .query_row(
            "SELECT last_id FROM product_identity_sequence WHERE singleton = 1",
            [],
            |row| row.get(0),
        )
        .map_err(AppError::from)?;
    let mut next = last_id
        .checked_add(1)
        .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
    loop {
        let candidate = format!("P{next:06}");
        if !exists_sku(conn, &candidate, None)? {
            return Ok(candidate);
        }
        next = next
            .checked_add(1)
            .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
    }
}

pub struct NewProductRow<'a> {
    pub sku: &'a str,
    pub barcode: Option<&'a str>,
    pub name: &'a str,
    pub description: &'a str,
    pub category_id: Option<i64>,
    pub price_minor: i64,
    pub discount_price_minor: Option<i64>,
    pub cost_minor: i64,
    pub stock_qty: i64,
    pub reorder_level: i64,
    pub is_active: bool,
    pub search_text: &'a str,
}

pub fn insert(conn: &Connection, p: NewProductRow<'_>, now: i64) -> AppResult<i64> {
    let id = next_product_id(conn)?;
    conn.execute(
        "INSERT INTO products(
            id, sku, barcode, name, description, category_id, price_minor,
            discount_price_minor, cost_minor, stock_qty, reorder_level, is_active,
            search_text, created_at, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?14)",
        params![
            id,
            p.sku,
            p.barcode,
            p.name,
            p.description,
            p.category_id,
            p.price_minor,
            p.discount_price_minor,
            p.cost_minor,
            p.stock_qty,
            p.reorder_level,
            if p.is_active { 1 } else { 0 },
            p.search_text,
            now,
        ],
    )
    .map_err(AppError::from)?;
    Ok(id)
}

pub fn update(
    conn: &Connection,
    id: i64,
    edit: &ProductEdit,
    search_text: &str,
    now: i64,
) -> AppResult<()> {
    conn.execute(
        "UPDATE products SET sku = ?1, barcode = ?2, name = ?3, description = ?4,
         category_id = ?5, price_minor = ?6, discount_price_minor = ?7,
         cost_minor = ?8, reorder_level = ?9, is_active = ?10, search_text = ?11,
         updated_at = ?12 WHERE id = ?13",
        params![
            edit.sku,
            edit.barcode,
            edit.name,
            edit.description,
            edit.category_id,
            edit.price_minor,
            edit.discount_price_minor,
            edit.cost_minor,
            edit.reorder_level,
            if edit.is_active { 1 } else { 0 },
            search_text,
            now,
            id,
        ],
    )
    .map_err(AppError::from)?;
    Ok(())
}

pub fn set_search_text(conn: &Connection, id: i64, search_text: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE products SET search_text = ?1 WHERE id = ?2",
        params![search_text, id],
    )
    .map_err(AppError::from)?;
    Ok(())
}

pub fn set_cost(conn: &Connection, id: i64, cost_minor: i64, now: i64) -> AppResult<()> {
    let changed = conn
        .execute(
            "UPDATE products SET cost_minor = ?1, updated_at = ?2 WHERE id = ?3",
            params![cost_minor, now, id],
        )
        .map_err(AppError::from)?;
    if changed != 1 {
        return Err(AppError::new("error.product_missing"));
    }
    Ok(())
}

pub fn set_active(conn: &Connection, id: i64, active: bool, now: i64) -> AppResult<()> {
    conn.execute(
        "UPDATE products SET is_active = ?1, updated_at = ?2 WHERE id = ?3",
        params![if active { 1 } else { 0 }, now, id],
    )
    .map_err(AppError::from)?;
    Ok(())
}

pub type CategoryProductRow = (i64, String, String, String, Option<String>, String);

pub fn category_products(
    conn: &Connection,
    category_id: i64,
) -> AppResult<Vec<CategoryProductRow>> {
    let mut stmt = conn
        .prepare(
            "SELECT p.id, p.name, p.description, p.sku, p.barcode, COALESCE(c.name, '')
             FROM products p LEFT JOIN categories c ON c.id = p.category_id
             WHERE p.category_id = ?1",
        )
        .map_err(AppError::from)?;
    let rows = stmt
        .query_map([category_id], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        })
        .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}

/// Every product with its category name (empty when uncategorized), used to
/// rebuild the search index without skipping `category_id IS NULL` rows.
pub fn all_products_for_search(conn: &Connection) -> AppResult<Vec<CategoryProductRow>> {
    let mut stmt = conn
        .prepare(
            "SELECT p.id, p.name, p.description, p.sku, p.barcode, COALESCE(c.name, '')
             FROM products p LEFT JOIN categories c ON c.id = p.category_id",
        )
        .map_err(AppError::from)?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        })
        .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}

pub fn upsert_image(
    conn: &Connection,
    product_id: i64,
    image: &ProductImage,
    now: i64,
) -> AppResult<()> {
    conn.execute(
        "INSERT INTO product_images(product_id, mime_type, bytes, width, height, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(product_id) DO UPDATE SET
             mime_type = excluded.mime_type, bytes = excluded.bytes,
             width = excluded.width, height = excluded.height, updated_at = excluded.updated_at",
        params![
            product_id,
            image.mime_type,
            image.bytes,
            image.width,
            image.height,
            now
        ],
    )
    .map_err(AppError::from)?;
    Ok(())
}

pub fn get_image(conn: &Connection, product_id: i64) -> AppResult<Option<ProductImage>> {
    conn.query_row(
        "SELECT mime_type, bytes, width, height FROM product_images WHERE product_id = ?1",
        [product_id],
        |row| {
            Ok(ProductImage {
                mime_type: row.get(0)?,
                bytes: row.get(1)?,
                width: row.get(2)?,
                height: row.get(3)?,
            })
        },
    )
    .optional()
    .map_err(AppError::from)
}

/// Load image data URLs for the given products in a single query.
pub fn image_data_urls(conn: &Connection, product_ids: &[i64]) -> AppResult<HashMap<i64, String>> {
    let mut map = HashMap::new();
    if product_ids.is_empty() {
        return Ok(map);
    }
    let placeholders = std::iter::repeat_n("?", product_ids.len())
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        "SELECT product_id, mime_type, bytes FROM product_images WHERE product_id IN ({placeholders})"
    );
    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let rows = stmt
        .query_map(params_from_iter(product_ids.iter()), |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Vec<u8>>(2)?,
            ))
        })
        .map_err(AppError::from)?;
    for row in rows {
        let (id, mime, bytes) = row.map_err(AppError::from)?;
        map.insert(id, crate::platform::images::data_url(&mime, &bytes));
    }
    Ok(map)
}

pub fn delete_image(conn: &Connection, product_id: i64) -> AppResult<()> {
    conn.execute(
        "DELETE FROM product_images WHERE product_id = ?1",
        [product_id],
    )
    .map_err(AppError::from)?;
    Ok(())
}

pub fn insert_tombstone(
    conn: &Connection,
    product: &Product,
    deleted_by: i64,
    now: i64,
    reason: &str,
    deletion_movement_id: Option<i64>,
) -> AppResult<()> {
    conn.execute(
        "INSERT INTO product_tombstones(
            original_product_id, sku, barcode, name, deleted_by, deleted_at,
            reason, stock_at_deletion, deletion_movement_id
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            product.id,
            product.sku,
            product.barcode,
            product.name,
            deleted_by,
            now,
            reason,
            product.stock_qty,
            deletion_movement_id
        ],
    )
    .map_err(AppError::from)?;
    Ok(())
}

pub fn delete_product_row(conn: &Connection, product_id: i64) -> AppResult<()> {
    let changed = conn
        .execute("DELETE FROM products WHERE id = ?1", [product_id])
        .map_err(AppError::from)?;
    if changed != 1 {
        return Err(AppError::new("error.product_missing"));
    }
    Ok(())
}

pub fn low_stock(conn: &Connection, limit: i64) -> AppResult<Vec<Product>> {
    let sql = format!(
        "{} WHERE p.is_active = 1 AND p.stock_qty <= p.reorder_level
         ORDER BY p.stock_qty ASC, p.name LIMIT ?1",
        base_select()
    );
    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let rows = stmt
        .query_map([limit.clamp(1, 500)], map_product)
        .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}

pub fn low_stock_count(conn: &Connection) -> AppResult<i64> {
    conn.query_row(
        "SELECT COUNT(*) FROM products WHERE is_active = 1 AND stock_qty <= reorder_level",
        [],
        |row| row.get(0),
    )
    .map_err(AppError::from)
}

pub fn valuation(conn: &Connection) -> AppResult<(i64, i64, i64)> {
    // Aggregated in Rust with `i128` checked math (AUD-05): SQLite would promote
    // `stock_qty * cost_minor` overflow to REAL and clamp `CAST(... AS INTEGER)`
    // to `i64::MAX`. Overflow -> `error.numeric_overflow`.
    let mut stmt = conn
        .prepare(
            "SELECT stock_qty, cost_minor, COALESCE(discount_price_minor, price_minor)
             FROM products WHERE is_active = 1",
        )
        .map_err(AppError::from)?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .map_err(AppError::from)?;

    let mut cost_value: i128 = 0;
    let mut retail_value: i128 = 0;
    let mut total_units: i128 = 0;
    for row in rows {
        let (stock_qty, cost_minor, retail_minor) = row.map_err(AppError::from)?;
        let stock = stock_qty as i128;
        cost_value = stock
            .checked_mul(cost_minor as i128)
            .and_then(|value| cost_value.checked_add(value))
            .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
        retail_value = stock
            .checked_mul(retail_minor as i128)
            .and_then(|value| retail_value.checked_add(value))
            .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
        total_units = total_units
            .checked_add(stock)
            .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
    }
    let narrow =
        |value: i128| i64::try_from(value).map_err(|_| AppError::new("error.numeric_overflow"));
    Ok((
        narrow(cost_value)?,
        narrow(retail_value)?,
        narrow(total_units)?,
    ))
}
