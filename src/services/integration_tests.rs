use crate::data::db::Db;
use crate::domain::product::{NewProduct, Product};
use crate::domain::returns::{ManagerCredentials, ReturnRequest};
use crate::domain::sale::{Cart, CheckoutRequest, PaymentMethod, SaleStatus};
use crate::domain::settings::Settings;
use crate::domain::user::{Actor, User};
use crate::services::auth::{self, LoginOutcome};
use crate::services::password::PasswordHasher;
use crate::services::{catalog, checkout, returns, users};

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
    fixture.actor = cashier_actor.clone();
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
