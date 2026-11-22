use crate::data::db::Db;
use crate::domain::product::{NewProduct, Product};
use crate::domain::returns::{ManagerCredentials, ReturnRequest};
use crate::domain::sale::{Cart, CheckoutRequest, PaymentMethod, SaleStatus};
use crate::domain::settings::Settings;
use crate::domain::user::{Actor, Role, User};
use crate::services::auth::{self, LoginOutcome};
use crate::services::password::PasswordHasher;
use crate::services::{catalog, checkout, inventory, reports, returns, users};
use crate::services::settings as settings_service;

const ADMIN_PASSWORD: &str = "AdminPass123";
const CASHIER_PASSWORD: &str = "CashierPass123";

struct Fixture {
    db: Db,
    hasher: PasswordHasher,
    actor: Actor,
    user: User,
    settings: Settings,
}

fn setup() -> Fixture {
    let db = Db::open_in_memory().expect("in-memory db");
    let hasher = PasswordHasher::new(None);
    let result = auth::setup_admin(
        &db,
        &hasher,
        "admin",
        "Store Admin",
        ADMIN_PASSWORD,
        ADMIN_PASSWORD,
        true,
    )
    .expect("setup admin");
    assert!(result.recovery_code.is_some());

    let session = match auth::login(&db, &hasher, "admin", ADMIN_PASSWORD, 0).expect("login") {
        LoginOutcome::LoggedIn(session) => session,
        other => panic!("unexpected login outcome: {other:?}"),
    };
    let shift_id = session.shift.as_ref().expect("shift").id;
    let actor = Actor::new(session.user.id, session.user.role, Some(shift_id));
    let settings = Settings::default();
    Fixture {
        db,
        hasher,
        actor,
        user: session.user,
        settings,
    }
}

fn create_product(db: &Db, actor: &Actor, price_minor: i64, stock: i64) -> Product {
    catalog::create_product(
        actor,
        db,
        NewProduct {
            sku: None,
            barcode: None,
            name: "Test Product".to_string(),
            description: String::new(),
            category_id: None,
            unit: "قطعة".to_string(),
            price_minor,
            discount_price_minor: None,
            cost_minor: price_minor / 2,
            initial_stock: stock,
            reorder_level: 1,
            is_active: true,
        },
    )
    .expect("create product")
}

fn cart_for(product: &Product, quantity: i64) -> Cart {
    let mut cart = Cart::default();
    cart.add(checkout::line_for(product, quantity));
    cart
}

fn checkout_cash(
    fixture: &Fixture,
    product: &Product,
    quantity: i64,
    received: i64,
) -> crate::domain::sale::SaleDetail {
    checkout::checkout(
        &fixture.actor,
        &fixture.db,
        &CheckoutRequest {
            cart: cart_for(product, quantity),
            payment_method: PaymentMethod::Cash,
            cash_received_minor: Some(received),
        },
        &fixture.settings,
    )
    .expect("checkout")
}

#[test]
fn sale_and_partial_return_keep_ledger_consistent() {
    let fixture = setup();
    let product = create_product(&fixture.db, &fixture.actor, 1_000, 10);

    let sale = checkout_cash(&fixture, &product, 2, 5_000);
    assert_eq!(sale.sale.total_minor, 2_000);
    assert_eq!(sale.sale.change_minor, Some(3_000));
    assert!(sale.sale.receipt_no.starts_with("INV-"));
    assert_eq!(
        catalog::find_product(&fixture.db, product.id)
            .unwrap()
            .stock_qty,
        8
    );

    let eligibility = returns::eligibility(
        &fixture.actor,
        &fixture.db,
        sale.sale.id,
        &fixture.settings,
        false,
    )
    .expect("eligibility");
    assert_eq!(eligibility.lines.len(), 1);
    assert_eq!(eligibility.lines[0].remaining_quantity, 2);

    let request = ReturnRequest {
        sale_id: sale.sale.id,
        receipt_no: Some(sale.sale.receipt_no.clone()),
        items: vec![(eligibility.lines[0].sale_item_id, 1)],
        reason: "damaged".to_string(),
        note: None,
        receiptless: false,
        approval: None,
    };
    let first = returns::create_return(
        &fixture.actor,
        &fixture.db,
        &fixture.hasher,
        &fixture.settings,
        &request,
    )
    .expect("partial return");
    assert_eq!(first.ret.total_minor, 1_000);
    assert_eq!(
        catalog::find_product(&fixture.db, product.id)
            .unwrap()
            .stock_qty,
        9
    );

    let refreshed = returns::lookup_by_receipt(&fixture.db, &sale.sale.receipt_no).unwrap();
    assert_eq!(refreshed.sale.status, SaleStatus::PartiallyRefunded);
    assert_eq!(refreshed.items[0].refunded_quantity, 1);

    let second = ReturnRequest {
        items: vec![(eligibility.lines[0].sale_item_id, 1)],
        ..request
    };
    let full = returns::create_return(
        &fixture.actor,
        &fixture.db,
        &fixture.hasher,
        &fixture.settings,
        &second,
    )
    .expect("full return");
    assert_eq!(full.ret.total_minor, 1_000);
    assert_eq!(
        catalog::find_product(&fixture.db, product.id)
            .unwrap()
            .stock_qty,
        10
    );
    let refreshed = returns::lookup_by_receipt(&fixture.db, &sale.sale.receipt_no).unwrap();
    assert_eq!(refreshed.sale.status, SaleStatus::FullyRefunded);

    let duplicate = returns::create_return(
        &fixture.actor,
        &fixture.db,
        &fixture.hasher,
        &fixture.settings,
        &second,
    );
    assert_eq!(
        duplicate.unwrap_err().key,
        "error.sale_fully_refunded".to_string()
    );
}

#[test]
fn insufficient_stock_rolls_back_the_whole_sale() {
    let fixture = setup();
    let product = create_product(&fixture.db, &fixture.actor, 1_000, 1);

    let failure = checkout::checkout(
        &fixture.actor,
        &fixture.db,
        &CheckoutRequest {
            cart: cart_for(&product, 2),
            payment_method: PaymentMethod::Cash,
            cash_received_minor: Some(5_000),
        },
        &fixture.settings,
    )
    .expect_err("sale should fail");
    assert_eq!(failure.key, "error.insufficient_stock");

    assert_eq!(
        catalog::find_product(&fixture.db, product.id)
            .unwrap()
            .stock_qty,
        1
    );
    let conn = fixture.db.lock().unwrap();
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM sales", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn late_cashier_return_requires_admin_approval() {
    let mut fixture = setup();
    let product = create_product(&fixture.db, &fixture.actor, 1_000, 5);

    let (cashier, temporary) = users::create(
        &fixture.actor,
        &fixture.db,
        &fixture.hasher,
        "cashier",
        "Front Desk",
        crate::domain::user::Role::Cashier,
    )
    .expect("create cashier");
    auth::complete_forced_change(
        &fixture.db,
        &fixture.hasher,
        cashier.id,
        CASHIER_PASSWORD,
        CASHIER_PASSWORD,
        "cashier",
    )
    .expect("forced change");

    auth::close_current_shift(
        &fixture.db,
        &fixture.user,
        fixture.actor.shift_id.unwrap(),
        Some(0),
        None,
        crate::domain::shift::END_REASON_LOGOUT,
    )
    .expect("close admin shift");

    assert!(!temporary.is_empty());

    let session = match auth::login(&fixture.db, &fixture.hasher, "cashier", CASHIER_PASSWORD, 0)
        .expect("cashier login")
    {
        LoginOutcome::LoggedIn(session) => session,
        other => panic!("unexpected cashier login outcome: {other:?}"),
    };
    let cashier_actor = Actor::new(
        session.user.id,
        session.user.role,
        Some(session.shift.as_ref().expect("cashier shift").id),
    );
    fixture.actor = cashier_actor;
    fixture.settings.return_window_days = 0;

    let sale = checkout_cash(&fixture, &product, 1, 1_000);
    std::thread::sleep(std::time::Duration::from_millis(10));

    let eligibility = returns::eligibility(
        &cashier_actor,
        &fixture.db,
        sale.sale.id,
        &fixture.settings,
        false,
    )
    .expect("eligibility");
    assert!(eligibility.is_late);
    assert!(eligibility.requires_approval);

    let base_request = ReturnRequest {
        sale_id: sale.sale.id,
        receipt_no: Some(sale.sale.receipt_no.clone()),
        items: vec![(eligibility.lines[0].sale_item_id, 1)],
        reason: "late return".to_string(),
        note: None,
        receiptless: false,
        approval: None,
    };

    let rejected = returns::create_return(
        &cashier_actor,
        &fixture.db,
        &fixture.hasher,
        &fixture.settings,
        &base_request,
    )
    .expect_err("approval required");
    assert_eq!(rejected.key, "return.approval_required");

    let approved_request = ReturnRequest {
        approval: Some(ManagerCredentials {
            username: "admin".to_string(),
            password: ADMIN_PASSWORD.to_string(),
        }),
        ..base_request
    };
    let approved = returns::create_return(
        &cashier_actor,
        &fixture.db,
        &fixture.hasher,
        &fixture.settings,
        &approved_request,
    )
    .expect("approved late return");
    assert_eq!(approved.ret.approved_by, Some(fixture.user.id));
}

#[test]
fn last_active_admin_cannot_be_deactivated_or_demoted() {
    let fixture = setup();
    let deactivate = users::set_active(&fixture.actor, &fixture.db, fixture.user.id, false);
    assert_eq!(deactivate.unwrap_err().key, "error.self_deactivate");

    let demote = users::set_role(
        &fixture.actor,
        &fixture.db,
        fixture.user.id,
        crate::domain::user::Role::Cashier,
    );
    assert_eq!(demote.unwrap_err().key, "error.last_admin");
}

#[test]
fn repair_reconciliation_resolves_cached_vs_ledger_drift() {
    let fixture = setup();
    let product = create_product(&fixture.db, &fixture.actor, 1_000, 10);
    {
        let conn = fixture.db.lock().unwrap();
        conn.execute(
            "UPDATE products SET stock_qty = 6 WHERE id = ?1",
            [product.id],
        )
        .unwrap();
    }
    let repaired = inventory::repair_reconciliation(&fixture.actor, &fixture.db).unwrap();
    assert_eq!(repaired, 1);
    assert!(inventory::reconciliation(&fixture.actor, &fixture.db)
        .unwrap()
        .is_empty());
    assert_eq!(
        catalog::find_product(&fixture.db, product.id)
            .unwrap()
            .stock_qty,
        10
    );

    // Negative ledger: clamp stock to zero and compensate the ledger to zero.
    {
        let conn = fixture.db.lock().unwrap();
        conn.execute(
            "INSERT INTO stock_movements(product_id, delta, balance_after, movement_type, actor_id, created_at)
             VALUES (?1, -20, 0, 'adjustment', ?2, 0)",
            rusqlite::params![product.id, fixture.user.id],
        )
        .unwrap();
    }
    inventory::repair_reconciliation(&fixture.actor, &fixture.db).unwrap();
    assert!(inventory::reconciliation(&fixture.actor, &fixture.db)
        .unwrap()
        .is_empty());
    assert_eq!(
        catalog::find_product(&fixture.db, product.id)
            .unwrap()
            .stock_qty,
        0
    );
}

#[test]
fn profit_is_zero_after_full_refund_of_taxed_sale() {
    let mut fixture = setup();
    fixture.settings.tax_enabled = true;
    fixture.settings.tax_rate_bps = 1400;
    fixture.settings.tax_inclusive = false;
    let product = create_product(&fixture.db, &fixture.actor, 10_000, 5);

    let sale = checkout_cash(&fixture, &product, 2, 30_000);
    assert_eq!(
        reports::profit(&fixture.actor, &fixture.db, 0, i64::MAX).unwrap(),
        10_000
    );

    let eligibility = returns::eligibility(
        &fixture.actor,
        &fixture.db,
        sale.sale.id,
        &fixture.settings,
        false,
    )
    .unwrap();
    let request = ReturnRequest {
        sale_id: sale.sale.id,
        receipt_no: Some(sale.sale.receipt_no.clone()),
        items: vec![(eligibility.lines[0].sale_item_id, 1)],
        reason: "refund".to_string(),
        note: None,
        receiptless: false,
        approval: None,
    };
    returns::create_return(
        &fixture.actor,
        &fixture.db,
        &fixture.hasher,
        &fixture.settings,
        &request,
    )
    .unwrap();
    // 50% refunded yields exactly 50% of the initial profit.
    assert_eq!(
        reports::profit(&fixture.actor, &fixture.db, 0, i64::MAX).unwrap(),
        5_000
    );
    returns::create_return(
        &fixture.actor,
        &fixture.db,
        &fixture.hasher,
        &fixture.settings,
        &request,
    )
    .unwrap();
    assert_eq!(
        reports::profit(&fixture.actor, &fixture.db, 0, i64::MAX).unwrap(),
        0
    );

    // Tax-inclusive variant: a full refund must also zero the profit.
    let mut inclusive = setup();
    inclusive.settings.tax_enabled = true;
    inclusive.settings.tax_rate_bps = 1400;
    inclusive.settings.tax_inclusive = true;
    let product = create_product(&inclusive.db, &inclusive.actor, 10_000, 5);
    let sale = checkout_cash(&inclusive, &product, 1, 10_000);
    assert!(reports::profit(&inclusive.actor, &inclusive.db, 0, i64::MAX).unwrap() > 0);
    let eligibility = returns::eligibility(
        &inclusive.actor,
        &inclusive.db,
        sale.sale.id,
        &inclusive.settings,
        false,
    )
    .unwrap();
    let request = ReturnRequest {
        sale_id: sale.sale.id,
        receipt_no: Some(sale.sale.receipt_no.clone()),
        items: vec![(eligibility.lines[0].sale_item_id, 1)],
        reason: "refund".to_string(),
        note: None,
        receiptless: false,
        approval: None,
    };
    returns::create_return(
        &inclusive.actor,
        &inclusive.db,
        &inclusive.hasher,
        &inclusive.settings,
        &request,
    )
    .unwrap();
    assert_eq!(
        reports::profit(&inclusive.actor, &inclusive.db, 0, i64::MAX).unwrap(),
        0
    );
}

#[test]
fn rebuild_search_index_includes_uncategorized_products() {
    let fixture = setup();
    let product = create_product(&fixture.db, &fixture.actor, 1_000, 3);
    assert!(product.category_id.is_none());
    {
        let conn = fixture.db.lock().unwrap();
        conn.execute(
            "UPDATE products SET search_text = '' WHERE id = ?1",
            [product.id],
        )
        .unwrap();
    }
    assert!(catalog::search_for_sale(&fixture.db, "Test Product")
        .unwrap()
        .is_empty());
    let count = catalog::rebuild_search_index(&fixture.actor, &fixture.db).unwrap();
    assert_eq!(count, 1);
    let found = catalog::search_for_sale(&fixture.db, "Test Product").unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, product.id);
}

#[test]
fn append_only_triggers_protect_returns_auth_events_and_sales_tax() {
    let fixture = setup();
    let product = create_product(&fixture.db, &fixture.actor, 1_000, 5);
    let sale = checkout_cash(&fixture, &product, 1, 1_000);
    let eligibility = returns::eligibility(
        &fixture.actor,
        &fixture.db,
        sale.sale.id,
        &fixture.settings,
        false,
    )
    .unwrap();
    let request = ReturnRequest {
        sale_id: sale.sale.id,
        receipt_no: Some(sale.sale.receipt_no.clone()),
        items: vec![(eligibility.lines[0].sale_item_id, 1)],
        reason: "refund".to_string(),
        note: None,
        receiptless: false,
        approval: None,
    };
    let ret = returns::create_return(
        &fixture.actor,
        &fixture.db,
        &fixture.hasher,
        &fixture.settings,
        &request,
    )
    .unwrap();

    let conn = fixture.db.lock().unwrap();
    assert!(conn
        .execute(
            "UPDATE returns SET reason = 'tampered' WHERE id = ?1",
            [ret.ret.id]
        )
        .is_err());
    assert!(conn
        .execute(
            "UPDATE return_items SET quantity = 99 WHERE return_id = ?1",
            [ret.ret.id]
        )
        .is_err());
    assert!(conn
        .execute("UPDATE auth_events SET event_type = 'tampered'", [])
        .is_err());
    assert!(conn.execute("DELETE FROM auth_events", []).is_err());
    assert!(conn
        .execute(
            "UPDATE sales SET tax_rate_bps = 9999 WHERE id = ?1",
            [sale.sale.id]
        )
        .is_err());
    assert!(conn
        .execute(
            "UPDATE sales SET tax_inclusive = CASE WHEN tax_inclusive = 1 THEN 0 ELSE 1 END WHERE id = ?1",
            [sale.sale.id]
        )
        .is_err());
}

#[test]
fn unlock_and_reauth_enforce_brute_force_lockout() {
    let fixture = setup();
    for _ in 0..5 {
        let failure =
            auth::unlock(&fixture.db, &fixture.hasher, &fixture.user, "WrongPass123")
                .unwrap_err();
        assert_eq!(failure.key, "auth.wrong_password");
    }
    // The 6th attempt is locked out even with the correct password.
    let locked =
        auth::unlock(&fixture.db, &fixture.hasher, &fixture.user, ADMIN_PASSWORD).unwrap_err();
    assert_eq!(locked.key, "auth.locked");

    for _ in 0..5 {
        let failure = auth::require_current_password(
            &fixture.db,
            &fixture.hasher,
            fixture.user.id,
            "WrongPass123",
        )
        .unwrap_err();
        assert_eq!(failure.key, "auth.wrong_password");
    }
    let locked = auth::require_current_password(
        &fixture.db,
        &fixture.hasher,
        fixture.user.id,
        ADMIN_PASSWORD,
    )
    .unwrap_err();
    assert_eq!(locked.key, "auth.locked");
}

#[test]
fn forced_password_change_rejects_same_temporary_password() {
    let fixture = setup();
    let (cashier, temporary) = users::create(
        &fixture.actor,
        &fixture.db,
        &fixture.hasher,
        "cashier",
        "Front Desk",
        Role::Cashier,
    )
    .unwrap();
    let failure = auth::complete_forced_change(
        &fixture.db,
        &fixture.hasher,
        cashier.id,
        &temporary,
        &temporary,
        "cashier",
    )
    .unwrap_err();
    assert_eq!(failure.key, "error.password_same_as_old");
}

#[test]
fn stale_actor_is_rejected_after_deactivation_or_demotion() {
    let fixture = setup();
    let (other, temporary) = users::create(
        &fixture.actor,
        &fixture.db,
        &fixture.hasher,
        "admin_two",
        "Second Admin",
        Role::Admin,
    )
    .unwrap();
    auth::complete_forced_change(
        &fixture.db,
        &fixture.hasher,
        other.id,
        "OtherPass123",
        "OtherPass123",
        "admin_two",
    )
    .unwrap();
    assert!(!temporary.is_empty());
    let stale = Actor::new(other.id, Role::Admin, None);

    users::set_active(&fixture.actor, &fixture.db, other.id, false).unwrap();
    let failure = create_product_result(&fixture.db, &stale);
    assert_eq!(failure.unwrap_err().key, "auth.inactive");

    users::set_active(&fixture.actor, &fixture.db, other.id, true).unwrap();
    users::set_role(&fixture.actor, &fixture.db, other.id, Role::Cashier).unwrap();
    let failure = create_product_result(&fixture.db, &stale);
    assert_eq!(failure.unwrap_err().key, "error.forbidden");
}

fn create_product_result(
    db: &Db,
    actor: &Actor,
) -> crate::domain::errors::AppResult<Product> {
    catalog::create_product(
        actor,
        db,
        NewProduct {
            sku: None,
            barcode: None,
            name: "Stale Actor Product".to_string(),
            description: String::new(),
            category_id: None,
            unit: "قطعة".to_string(),
            price_minor: 1_000,
            discount_price_minor: None,
            cost_minor: 500,
            initial_stock: 1,
            reorder_level: 1,
            is_active: true,
        },
    )
}

#[test]
fn force_end_shift_respects_manager_override_setting() {
    let mut fixture = setup();
    fixture.settings.manager_override_enabled = false;
    settings_service::update(&fixture.actor, &fixture.db, &fixture.settings).unwrap();
    let failure =
        auth::force_end_active_shift(&fixture.db, &fixture.hasher, "admin", ADMIN_PASSWORD)
            .unwrap_err();
    assert_eq!(failure.key, "error.approval_disabled");
}

#[test]
fn duplicate_cart_lines_are_coalesced_before_stock_check() {
    let fixture = setup();
    let product = create_product(&fixture.db, &fixture.actor, 1_000, 1);
    let mut cart = Cart::default();
    cart.lines.push(checkout::line_for(&product, 1));
    cart.lines.push(checkout::line_for(&product, 1));

    let failure = checkout::checkout(
        &fixture.actor,
        &fixture.db,
        &CheckoutRequest {
            cart: cart.clone(),
            payment_method: PaymentMethod::Cash,
            cash_received_minor: Some(5_000),
        },
        &fixture.settings,
    )
    .unwrap_err();
    assert_eq!(failure.key, "error.insufficient_stock");

    let validation = checkout::revalidate(&fixture.db, &cart).unwrap();
    assert_eq!(validation.cart.lines.len(), 1);
    assert_eq!(validation.cart.lines[0].quantity, 1);
}

#[test]
fn active_product_cannot_use_inactive_category() {
    let fixture = setup();
    let category = catalog::create_category(&fixture.actor, &fixture.db, "Drinks").unwrap();
    catalog::set_category_active(&fixture.actor, &fixture.db, category.id, false).unwrap();
    let failure = catalog::create_product(
        &fixture.actor,
        &fixture.db,
        NewProduct {
            sku: None,
            barcode: None,
            name: "Soda".to_string(),
            description: String::new(),
            category_id: Some(category.id),
            unit: "قطعة".to_string(),
            price_minor: 1_000,
            discount_price_minor: None,
            cost_minor: 500,
            initial_stock: 1,
            reorder_level: 1,
            is_active: true,
        },
    )
    .unwrap_err();
    assert_eq!(failure.key, "error.category_inactive");
}

#[test]
fn virtual_dom_renders_auth_split_and_lock_overlay_without_untranslated_keys_or_logout_loophole() {
    use dioxus::prelude::*;

    fn harness() -> Element {
        use_context_provider(|| crate::app::AppState::new_for_test(Settings::default(), true));
        rsx! {
            crate::views::shell::AuthSplit { title_key: "login_title", div { "login form" } }
            crate::views::shell::LockOverlay {}
        }
    }

    let mut dom = VirtualDom::new(harness);
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);
    assert!(html.contains("data-testid=\"auth-split-title\""));
    assert!(html.contains("data-testid=\"lock-overlay\""));
    assert!(html.contains("data-testid=\"lock-unlock-btn\""));
    // The lock screen must not offer an unauthenticated logout.
    let lock_section = html
        .split("data-testid=\"lock-overlay\"")
        .nth(1)
        .expect("lock overlay rendered");
    assert!(!lock_section.contains("logout"));
    // No raw translation keys leaked into the markup.
    for key in [
        "login_title",
        "lock_title",
        "lock_hint",
        "unlock",
        "auth_point_sell",
        "partial_refund",
    ] {
        assert!(
            !html.contains(&format!(">{key}<")),
            "raw key {key} rendered in HTML"
        );
    }
}
