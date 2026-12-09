use rusqlite::{params, Connection, OptionalExtension};

use crate::domain::errors::{AppError, AppResult};
use crate::domain::product::Category;
use crate::domain::text::normalize_search;

const COLUMNS: &str = "c.id, c.name, c.normalized_name, c.is_active,
    (SELECT COUNT(*) FROM products p WHERE p.category_id = c.id AND p.is_active = 1),
    (SELECT COUNT(*) FROM products p WHERE p.category_id = c.id)";

fn map_category(row: &rusqlite::Row<'_>) -> rusqlite::Result<Category> {
    Ok(Category {
        id: row.get(0)?,
        name: row.get(1)?,
        normalized_name: row.get(2)?,
        is_active: row.get::<_, i64>(3)? == 1,
        product_count: row.get(4)?,
        total_product_count: row.get(5)?,
    })
}

pub fn list(conn: &Connection, include_inactive: bool) -> AppResult<Vec<Category>> {
    let where_clause = if include_inactive {
        ""
    } else {
        "WHERE c.is_active = 1"
    };
    let sql = format!("SELECT {COLUMNS} FROM categories c {where_clause} ORDER BY c.name");
    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let rows = stmt.query_map([], map_category).map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}

pub fn find(conn: &Connection, id: i64) -> AppResult<Option<Category>> {
    let sql = format!("SELECT {COLUMNS} FROM categories c WHERE c.id = ?1");
    conn.query_row(&sql, [id], map_category)
        .optional()
        .map_err(AppError::from)
}

pub fn name_taken(
    conn: &Connection,
    name: &str,
    normalized: &str,
    except_id: Option<i64>,
) -> AppResult<bool> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM categories
             WHERE (name = ?1 OR normalized_name = ?2) AND (?3 IS NULL OR id <> ?3)",
            params![name, normalized, except_id],
            |row| row.get(0),
        )
        .map_err(AppError::from)?;
    Ok(count > 0)
}

pub fn insert(conn: &Connection, name: &str, now: i64) -> AppResult<i64> {
    let normalized = normalize_search(name);
    conn.execute(
        "INSERT INTO categories(name, normalized_name, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?3)",
        params![name, normalized, now],
    )
    .map_err(AppError::from)?;
    Ok(conn.last_insert_rowid())
}

pub fn rename(conn: &Connection, id: i64, name: &str, now: i64) -> AppResult<()> {
    let normalized = normalize_search(name);
    conn.execute(
        "UPDATE categories SET name = ?1, normalized_name = ?2, updated_at = ?3 WHERE id = ?4",
        params![name, normalized, now, id],
    )
    .map_err(AppError::from)?;
    Ok(())
}

pub fn set_active(conn: &Connection, id: i64, active: bool, now: i64) -> AppResult<()> {
    conn.execute(
        "UPDATE categories SET is_active = ?1, updated_at = ?2 WHERE id = ?3",
        params![if active { 1 } else { 0 }, now, id],
    )
    .map_err(AppError::from)?;
    Ok(())
}

pub fn delete(conn: &Connection, id: i64) -> AppResult<()> {
    let changed = conn
        .execute("DELETE FROM categories WHERE id = ?1", [id])
        .map_err(AppError::from)?;
    if changed != 1 {
        return Err(AppError::new("error.category_missing"));
    }
    Ok(())
}

pub fn active_product_count(conn: &Connection, id: i64) -> AppResult<i64> {
    conn.query_row(
        "SELECT COUNT(*) FROM products WHERE category_id = ?1 AND is_active = 1",
        [id],
        |row| row.get(0),
    )
    .map_err(AppError::from)
}
