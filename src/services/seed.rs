use crate::data::db::Db;
use crate::data::users;
use crate::domain::errors::AppResult;
use crate::domain::product::NewProduct;
use crate::domain::user::{Actor, Role};
use crate::services::password::PasswordHasher;
use crate::services::{catalog, users as users_service};

/// Development-only deterministic demo data.
///
/// Enabled by `HASEB_DEV_SEED=true` in debug builds when the database has no users.
pub fn seed_dev(db: &Db, hasher: &PasswordHasher) -> AppResult<()> {
    {
        let conn = db.lock()?;
        if users::count_users(&conn)? > 0 {
            return Ok(());
        }
    }

    let admin = crate::services::auth::setup_admin(
        db,
        hasher,
        "admin",
        "مدير النظام",
        "Admin12345",
        "Admin12345",
        false,
    )?;
    let actor = Actor::new(admin.admin.id, Role::Admin, None);
    let (_cashier, _) =
        users_service::create(&actor, db, hasher, "cashier", "أحمد الكاشير", Role::Cashier)?;

    let drinks = catalog::create_category(&actor, db, "مشروبات")?;
    let grocery = catalog::create_category(&actor, db, "بقالة")?;
    let cleaning = catalog::create_category(&actor, db, "منظفات")?;

    let samples = vec![
        (
            "شاي العروسة",
            "علبة شاي أسود 250 جرام",
            "P000101",
            Some("6221001000011"),
            drinks.id,
            3500,
            Some(2900),
            2200,
            40,
            10,
        ),
        (
            "قهوة عربية",
            "قهوة محمصة 200 جرام",
            "P000102",
            Some("6221001000028"),
            drinks.id,
            8500,
            None,
            6000,
            25,
            5,
        ),
        (
            "مياه معدنية 1.5 لتر",
            "زجاجة مياه",
            "P000103",
            Some("6221001000035"),
            drinks.id,
            700,
            None,
            450,
            120,
            24,
        ),
        (
            "أرز مصري 1 كجم",
            "أرز أبيض فاخر",
            "P000104",
            Some("6221001000042"),
            grocery.id,
            3200,
            None,
            2400,
            60,
            12,
        ),
        (
            "زيت عباد الشمس 1 لتر",
            "زيت طبخ",
            "P000105",
            Some("6221001000059"),
            grocery.id,
            8900,
            Some(8200),
            7000,
            30,
            8,
        ),
        (
            "سكر أبيض 1 كجم",
            "سكر ناعم",
            "P000106",
            Some("6221001000066"),
            grocery.id,
            2800,
            None,
            2100,
            55,
            10,
        ),
        (
            "سائل غسيل الأطباق",
            "سائل منظف 750 مل",
            "P000107",
            Some("6221001000073"),
            cleaning.id,
            4500,
            None,
            3100,
            18,
            6,
        ),
        (
            "مناديل ورقية",
            "علبة مناديل 200 منديل",
            "P000108",
            Some("6221001000080"),
            grocery.id,
            2500,
            None,
            1700,
            4,
            10,
        ),
    ];

    for (
        name,
        description,
        sku,
        barcode,
        category_id,
        price_minor,
        discount_price_minor,
        cost_minor,
        stock,
        reorder,
    ) in samples
    {
        catalog::create_product(
            &actor,
            db,
            NewProduct {
                sku: Some(sku.to_string()),
                barcode: barcode.map(str::to_string),
                name: name.to_string(),
                description: description.to_string(),
                category_id: Some(category_id),
                unit: "قطعة".to_string(),
                price_minor,
                discount_price_minor,
                cost_minor,
                initial_stock: stock,
                reorder_level: reorder,
                is_active: true,
            },
        )?;
    }

    eprintln!("DEV SEED: admin/Admin12345 cashier/Cashier12345");
    tracing::warn!("development seed data created; do not use in production");
    Ok(())
}
