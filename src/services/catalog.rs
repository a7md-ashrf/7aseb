use crate::data::db::Db;
use crate::data::stock::MovementType;
use crate::data::{audit, categories, products, stock};
use crate::domain::errors::{AppError, AppResult};
use crate::domain::product::{Category, NewProduct, Product, ProductEdit};
use crate::domain::text::{normalize_search, product_search_text};
use crate::domain::user::Actor;
use crate::platform::clock::now_ms;
use crate::platform::images;

fn attach_images(conn: &rusqlite::Connection, list: &mut [Product]) -> AppResult<()> {
    let ids = list.iter().map(|p| p.id).collect::<Vec<_>>();
    let mut images = products::image_data_urls(conn, &ids)?;
    for product in list.iter_mut() {
        product.image_data_url = images.remove(&product.id);
    }
    Ok(())
}

fn category_name(conn: &rusqlite::Connection, id: Option<i64>) -> AppResult<Option<String>> {
    match id {
        Some(id) => Ok(categories::find(conn, id)?.map(|c| c.name)),
        None => Ok(None),
    }
}

fn reindex_category(tx: &rusqlite::Connection, category_id: i64) -> AppResult<()> {
    for (id, name, description, sku, barcode, category) in
        products::category_products(tx, category_id)?
    {
        let text = product_search_text(
            &name,
            &description,
            &sku,
            barcode.as_deref(),
            Some(&category),
        );
        products::set_search_text(tx, id, &text)?;
    }
    Ok(())
}

pub fn list_categories(db: &Db, include_inactive: bool) -> AppResult<Vec<Category>> {
    let conn = db.lock()?;
    categories::list(&conn, include_inactive)
}

pub fn create_category(actor: &Actor, db: &Db, name: &str) -> AppResult<Category> {
    actor.require_admin()?;
    let name = name.trim();
    if name.chars().count() < 2 || name.chars().count() > 60 {
        return Err(AppError::new("error.category_name"));
    }
    let normalized = normalize_search(name);
    let now = now_ms();
    let id = db.txn(|tx| {
        if categories::name_taken(tx, name, &normalized, None)? {
            return Err(AppError::new("error.category_exists"));
        }
        let id = categories::insert(tx, name, now)?;
        audit::log(
            tx,
            Some(actor.user_id),
            "category_created",
            "category",
            Some(&id.to_string()),
            Some(serde_json::json!({"name": name})),
            actor.shift_id,
            now,
        )?;
        Ok(id)
    })?;
    let conn = db.lock()?;
    categories::find(&conn, id)?.ok_or_else(|| AppError::new("error.category_missing"))
}

pub fn rename_category(actor: &Actor, db: &Db, id: i64, name: &str) -> AppResult<()> {
    actor.require_admin()?;
    let name = name.trim();
    if name.chars().count() < 2 || name.chars().count() > 60 {
        return Err(AppError::new("error.category_name"));
    }
    let normalized = normalize_search(name);
    let now = now_ms();
    db.txn(|tx| {
        let existing =
            categories::find(tx, id)?.ok_or_else(|| AppError::new("error.category_missing"))?;
        if categories::name_taken(tx, name, &normalized, Some(id))? {
            return Err(AppError::new("error.category_exists"));
        }
        categories::rename(tx, id, name, now)?;
        reindex_category(tx, id)?;
        audit::log(
            tx,
            Some(actor.user_id),
            "category_renamed",
            "category",
            Some(&id.to_string()),
            Some(serde_json::json!({"old": existing.name, "new": name})),
            actor.shift_id,
            now,
        )?;
        Ok(())
    })
}

pub fn set_category_active(actor: &Actor, db: &Db, id: i64, active: bool) -> AppResult<()> {
    actor.require_admin()?;
    let now = now_ms();
    db.txn(|tx| {
        let existing =
            categories::find(tx, id)?.ok_or_else(|| AppError::new("error.category_missing"))?;
        if !active && categories::active_product_count(tx, id)? > 0 {
            return Err(AppError::new("error.category_has_products"));
        }
        categories::set_active(tx, id, active, now)?;
        audit::log(
            tx,
            Some(actor.user_id),
            if active {
                "category_activated"
            } else {
                "category_deactivated"
            },
            "category",
            Some(&id.to_string()),
            Some(serde_json::json!({"name": existing.name})),
            actor.shift_id,
            now,
        )?;
        Ok(())
    })
}

pub fn list_products(
    actor: &Actor,
    db: &Db,
    filter: &products::ProductFilter,
) -> AppResult<Vec<Product>> {
    actor.require_admin()?;
    let conn = db.lock()?;
    let mut list = products::list(&conn, filter)?;
    attach_images(&conn, &mut list)?;
    Ok(list)
}

pub fn find_product(db: &Db, id: i64) -> AppResult<Product> {
    let conn = db.lock()?;
    let mut product =
        products::find(&conn, id)?.ok_or_else(|| AppError::new("error.product_missing"))?;
    product.image_data_url =
        products::get_image(&conn, id)?.map(|img| images::data_url(&img.mime_type, &img.bytes));
    Ok(product)
}

pub fn search_for_sale(db: &Db, query: &str) -> AppResult<Vec<Product>> {
    let conn = db.lock()?;
    let mut list = products::search_for_sale(&conn, query, 10)?;
    attach_images(&conn, &mut list)?;
    Ok(list)
}

pub fn browse_for_sale(db: &Db, category_id: Option<i64>, limit: i64) -> AppResult<Vec<Product>> {
    let conn = db.lock()?;
    let filter = products::ProductFilter {
        query: String::new(),
        category_id,
        only_active: true,
        low_stock: false,
        limit,
        offset: 0,
    };
    let mut list = products::list(&conn, &filter)?;
    attach_images(&conn, &mut list)?;
    Ok(list)
}

pub fn create_product(actor: &Actor, db: &Db, new: NewProduct) -> AppResult<Product> {
    actor.require_admin()?;
    let new = new.validate()?;
    let now = now_ms();
    let id = db.txn(|tx| {
        let sku = match &new.sku {
            Some(sku) => sku.clone(),
            None => products::next_sku(tx)?,
        };
        if products::exists_sku(tx, &sku, None)? {
            return Err(AppError::new("error.sku_taken"));
        }
        if let Some(barcode) = &new.barcode {
            if products::exists_barcode(tx, barcode, None)? {
                return Err(AppError::new("error.barcode_taken"));
            }
        }
        let category = category_name(tx, new.category_id)?;
        let search_text = product_search_text(
            &new.name,
            &new.description,
            &sku,
            new.barcode.as_deref(),
            category.as_deref(),
        );
        let id = products::insert(
            tx,
            products::NewProductRow {
                sku: &sku,
                barcode: new.barcode.as_deref(),
                name: &new.name,
                description: &new.description,
                category_id: new.category_id,
                unit: &new.unit,
                price_minor: new.price_minor,
                discount_price_minor: new.discount_price_minor,
                cost_minor: new.cost_minor,
                stock_qty: 0,
                reorder_level: new.reorder_level,
                is_active: new.is_active,
                search_text: &search_text,
            },
            now,
        )?;
        if new.initial_stock > 0 {
            stock::write_movement(
                tx,
                id,
                new.initial_stock,
                MovementType::Initial,
                None,
                None,
                actor.user_id,
                Some("رصيد افتتاحي"),
                now,
            )?;
        }
        audit::log(
            tx,
            Some(actor.user_id),
            "product_created",
            "product",
            Some(&id.to_string()),
            Some(serde_json::json!({
                "sku": sku,
                "name": new.name,
                "price_minor": new.price_minor,
                "discount_price_minor": new.discount_price_minor,
                "cost_minor": new.cost_minor,
                "initial_stock": new.initial_stock
            })),
            actor.shift_id,
            now,
        )?;
        Ok(id)
    })?;
    find_product(db, id)
}

pub fn update_product(actor: &Actor, db: &Db, id: i64, edit: ProductEdit) -> AppResult<Product> {
    actor.require_admin()?;
    let edit = edit.validate()?;
    let now = now_ms();
    db.txn(|tx| {
        let old = products::find(tx, id)?.ok_or_else(|| AppError::new("error.product_missing"))?;
        if products::exists_sku(tx, &edit.sku, Some(id))? {
            return Err(AppError::new("error.sku_taken"));
        }
        if let Some(barcode) = &edit.barcode {
            if products::exists_barcode(tx, barcode, Some(id))? {
                return Err(AppError::new("error.barcode_taken"));
            }
        }
        let category = category_name(tx, edit.category_id)?;
        let search_text = product_search_text(
            &edit.name,
            &edit.description,
            &edit.sku,
            edit.barcode.as_deref(),
            category.as_deref(),
        );
        products::update(tx, id, &edit, &search_text, now)?;

        let mut changes = serde_json::Map::new();
        if old.price_minor != edit.price_minor {
            changes.insert("price_old".into(), old.price_minor.into());
            changes.insert("price_new".into(), edit.price_minor.into());
        }
        if old.discount_price_minor != edit.discount_price_minor {
            changes.insert(
                "discount_old".into(),
                serde_json::json!(old.discount_price_minor),
            );
            changes.insert(
                "discount_new".into(),
                serde_json::json!(edit.discount_price_minor),
            );
        }
        if old.cost_minor != edit.cost_minor {
            changes.insert("cost_old".into(), old.cost_minor.into());
            changes.insert("cost_new".into(), edit.cost_minor.into());
        }
        if old.name != edit.name {
            changes.insert("name_old".into(), old.name.clone().into());
            changes.insert("name_new".into(), edit.name.clone().into());
        }
        if old.sku != edit.sku {
            changes.insert("sku_old".into(), old.sku.clone().into());
            changes.insert("sku_new".into(), edit.sku.clone().into());
        }
        if old.is_active != edit.is_active {
            changes.insert("active_old".into(), old.is_active.into());
            changes.insert("active_new".into(), edit.is_active.into());
        }
        audit::log(
            tx,
            Some(actor.user_id),
            "product_updated",
            "product",
            Some(&id.to_string()),
            Some(serde_json::Value::Object(changes)),
            actor.shift_id,
            now,
        )?;
        Ok(())
    })?;
    find_product(db, id)
}

pub fn set_product_active(actor: &Actor, db: &Db, id: i64, active: bool) -> AppResult<()> {
    actor.require_admin()?;
    let now = now_ms();
    db.txn(|tx| {
        let product =
            products::find(tx, id)?.ok_or_else(|| AppError::new("error.product_missing"))?;
        products::set_active(tx, id, active, now)?;
        audit::log(
            tx,
            Some(actor.user_id),
            if active {
                "product_activated"
            } else {
                "product_deactivated"
            },
            "product",
            Some(&id.to_string()),
            Some(serde_json::json!({"name": product.name, "sku": product.sku})),
            actor.shift_id,
            now,
        )?;
        Ok(())
    })
}

pub fn set_product_image(actor: &Actor, db: &Db, id: i64, bytes: &[u8]) -> AppResult<String> {
    actor.require_admin()?;
    let processed = images::process(bytes)?;
    let now = now_ms();
    let image = crate::domain::product::ProductImage {
        mime_type: processed.mime_type.clone(),
        bytes: processed.bytes.clone(),
        width: processed.width,
        height: processed.height,
    };
    db.txn(|tx| {
        products::find(tx, id)?.ok_or_else(|| AppError::new("error.product_missing"))?;
        products::upsert_image(tx, id, &image, now)?;
        audit::log(
            tx,
            Some(actor.user_id),
            "product_image_updated",
            "product",
            Some(&id.to_string()),
            Some(serde_json::json!({"width": processed.width, "height": processed.height})),
            actor.shift_id,
            now,
        )?;
        Ok(())
    })?;
    Ok(images::data_url(&processed.mime_type, &processed.bytes))
}

pub fn image_data_url(db: &Db, product_id: i64) -> AppResult<Option<String>> {
    let conn = db.lock()?;
    Ok(products::get_image(&conn, product_id)?
        .map(|img| images::data_url(&img.mime_type, &img.bytes)))
}

pub fn product_count(db: &Db, only_active: bool) -> AppResult<i64> {
    let conn = db.lock()?;
    products::count(&conn, only_active)
}

pub fn low_stock(actor: &Actor, db: &Db, limit: i64) -> AppResult<Vec<Product>> {
    let _ = actor;
    let conn = db.lock()?;
    let mut list = products::low_stock(&conn, limit)?;
    attach_images(&conn, &mut list)?;
    Ok(list)
}

pub fn next_sku(db: &Db) -> AppResult<String> {
    let conn = db.lock()?;
    products::next_sku(&conn)
}

pub fn ledger_mismatches(actor: &Actor, db: &Db) -> AppResult<Vec<stock::LedgerMismatch>> {
    actor.require_admin()?;
    let conn = db.lock()?;
    stock::ledger_mismatches(&conn)
}

pub fn rebuild_search_index(actor: &Actor, db: &Db) -> AppResult<i64> {
    actor.require_admin()?;
    let now = now_ms();
    db.txn(|tx| {
        let ids = {
            let mut stmt = tx
                .prepare("SELECT id FROM categories WHERE normalized_name <> ''")
                .map_err(AppError::from)?;
            let rows = stmt
                .query_map([], |row| row.get::<_, i64>(0))
                .map_err(AppError::from)?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(AppError::from)?
        };
        let mut count = 0;
        for id in ids {
            reindex_category(tx, id)?;
            count += 1;
        }
        audit::log(
            tx,
            Some(actor.user_id),
            "search_index_rebuilt",
            "system",
            None,
            Some(serde_json::json!({"categories": count})),
            actor.shift_id,
            now,
        )?;
        Ok(count)
    })
}
