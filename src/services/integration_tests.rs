use crate::data::db::Db;
use crate::domain::product::{NewProduct, Product};
use crate::domain::returns::{ReturnDisposition, ReturnRequest, ReturnSelection};
use crate::domain::sale::{Cart, CheckoutRequest, PaymentMethod, SaleStatus};
use crate::domain::settings::Settings;
use crate::domain::user::{Actor, Role, User};
use crate::services::auth::{self, CredentialChange, LoginOutcome};
use crate::services::password::PasswordHasher;
use crate::services::{catalog, checkout, inventory, reports, returns, users};

const FIRST_USER_PASSWORD: &str = "UserPass123";
const SECOND_USER_PASSWORD: &str = "SecondPass123";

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
    let result = auth::setup_first_user(
        &db,
        &hasher,
        "ahmed",
        "Ahmed Ashraf",
        FIRST_USER_PASSWORD,
        FIRST_USER_PASSWORD,
        true,
    )
    .expect("setup first user");
    assert!(result.recovery_code.is_some());

    let session = match auth::login(&db, &hasher, "ahmed", FIRST_USER_PASSWORD, 0).expect("login") {
        LoginOutcome::LoggedIn(session) => session,
        other => panic!("unexpected login outcome: {other:?}"),
    };
    let shift_id = session.shift.as_ref().expect("shift").id;
    let actor = Actor::new(session.user.id, Some(shift_id));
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
            offer_discount_minor: 0,
            offer_note: None,
            credit: None,
        },
    )
    .expect("checkout")
}

fn login_as(fixture: &mut Fixture, username: &str, password: &str) -> Actor {
    if let Some(shift_id) = fixture.actor.shift_id {
        auth::close_current_shift(
            &fixture.db,
            &fixture.user,
            shift_id,
            Some(0),
            None,
            crate::domain::shift::END_REASON_LOGOUT,
        )
        .expect("close current shift");
    }
    let session =
        match auth::login(&fixture.db, &fixture.hasher, username, password, 0).expect("login") {
            LoginOutcome::LoggedIn(session) => session,
            other => panic!("unexpected login outcome: {other:?}"),
        };
    let actor = Actor::new(
        session.user.id,
        Some(session.shift.as_ref().expect("shift").id),
    );
    fixture.user = session.user;
    fixture.actor = actor;
    actor
}

fn create_cashier(fixture: &Fixture, username: &str, password: &str) -> User {
    let (user, _) = users::create(
        &fixture.actor,
        &fixture.db,
        &fixture.hasher,
        username,
        "Cashier",
        Role::Cashier,
    )
    .expect("create cashier");
    auth::complete_forced_change(
        &fixture.db,
        &fixture.hasher,
        user.id,
        password,
        password,
        username,
    )
    .expect("forced change");
    user
}

#[test]
fn cashier_is_limited_while_admin_keeps_privileged_mutations() {
    let mut fixture = setup();
    let product = create_product(&fixture.db, &fixture.actor, 1_000, 5);
    create_cashier(&fixture, "sara", SECOND_USER_PASSWORD);
    let cashier = login_as(&mut fixture, "sara", SECOND_USER_PASSWORD);

    let denied = catalog::create_product(
        &cashier,
        &fixture.db,
        NewProduct {
            sku: None,
            barcode: None,
            name: "Denied".to_string(),
            description: String::new(),
            category_id: None,
            price_minor: 500,
            discount_price_minor: None,
            cost_minor: 200,
            initial_stock: 1,
            reorder_level: 0,
            is_active: true,
        },
    )
    .unwrap_err();
    assert_eq!(denied.key, "error.admin_required");
    assert_eq!(
        inventory::adjust(
            &cashier,
            &fixture.db,
            product.id,
            1,
            "x",
            crate::data::stock::MovementType::Adjustment
        )
        .unwrap_err()
        .key,
        "error.admin_required"
    );
    assert_eq!(
        users::list(&cashier, &fixture.db).unwrap_err().key,
        "error.admin_required"
    );
    let sale = checkout_cash(&fixture, &product, 1, 1_000);
    assert_eq!(sale.sale.total_minor, 1_000);
    assert!(reports::dashboard(&cashier, &fixture.db).is_ok());

    login_as(&mut fixture, "ahmed", FIRST_USER_PASSWORD);
    inventory::adjust(
        &fixture.actor,
        &fixture.db,
        product.id,
        1,
        "admin adjustment",
        crate::data::stock::MovementType::Adjustment,
    )
    .expect("admin can adjust");
}

#[test]
fn last_active_admin_cannot_be_demoted() {
    let fixture = setup();
    let failure = users::update_user(
        &fixture.actor,
        &fixture.db,
        fixture.user.id,
        &fixture.user.username,
        &fixture.user.display_name,
        Role::Cashier,
    )
    .unwrap_err();
    assert_eq!(failure.key, "error.self_role_change");

    let conn = fixture.db.lock().unwrap();
    let trigger = conn.execute(
        "UPDATE users SET role = 'cashier' WHERE id = ?1",
        [fixture.user.id],
    );
    assert!(trigger.unwrap_err().to_string().contains("last admin"));
}

#[test]
fn stock_authorization_is_multi_use_cashier_bound_and_requires_funds() {
    let mut fixture = setup();
    let product = create_product(&fixture.db, &fixture.actor, 1_000, 0);
    let second = create_product(&fixture.db, &fixture.actor, 500, 0);
    let cashier = create_cashier(&fixture, "sara", SECOND_USER_PASSWORD);
    let admin = fixture.actor;
    crate::services::treasury::initialize(&admin, &fixture.db, 10_000)
        .expect("initialize treasury");
    let expires = crate::platform::clock::now_ms() + 60_000;
    let generated = crate::services::stock_authorization::generate(
        &admin,
        &fixture.db,
        &fixture.hasher,
        FIRST_USER_PASSWORD,
        cashier.id,
        expires,
        2,
        1,
    )
    .expect("generate keys");
    let code = generated[0].code.clone();

    login_as(&mut fixture, "sara", SECOND_USER_PASSWORD);
    let cashier_actor = fixture.actor;
    let updated = crate::services::stock_authorization::consume(
        &cashier_actor,
        &fixture.db,
        &fixture.hasher,
        &code,
        "stock delivered",
        &[
            crate::domain::treasury::PurchaseLineInput {
                product_id: product.id,
                quantity: 3,
                unit_cost_minor: 1_000,
            },
            crate::domain::treasury::PurchaseLineInput {
                product_id: second.id,
                quantity: 2,
                unit_cost_minor: 500,
            },
        ],
        &[crate::domain::treasury::PurchasePayment {
            source_kind: crate::domain::treasury::PurchaseSourceKind::PosCash,
            amount_minor: 4_000,
        }],
    )
    .expect("consume key");
    assert_eq!(updated.lines.len(), 2);
    assert_eq!(updated.total_quantity, 5);
    assert_eq!(
        catalog::find_product(&fixture.db, product.id)
            .unwrap()
            .stock_qty,
        3
    );
    assert_eq!(
        catalog::find_product(&fixture.db, second.id)
            .unwrap()
            .stock_qty,
        2
    );

    crate::services::stock_authorization::consume(
        &cashier_actor,
        &fixture.db,
        &fixture.hasher,
        &code,
        "second use",
        &[crate::domain::treasury::PurchaseLineInput {
            product_id: product.id,
            quantity: 1,
            unit_cost_minor: 1_000,
        }],
        &[crate::domain::treasury::PurchasePayment {
            source_kind: crate::domain::treasury::PurchaseSourceKind::PosCash,
            amount_minor: 1_000,
        }],
    )
    .expect("second use");

    let reused = crate::services::stock_authorization::consume(
        &cashier_actor,
        &fixture.db,
        &fixture.hasher,
        &code,
        "reuse",
        &[crate::domain::treasury::PurchaseLineInput {
            product_id: product.id,
            quantity: 1,
            unit_cost_minor: 1_000,
        }],
        &[crate::domain::treasury::PurchasePayment {
            source_kind: crate::domain::treasury::PurchaseSourceKind::PosCash,
            amount_minor: 1_000,
        }],
    )
    .unwrap_err();
    assert_eq!(reused.key, "error.stock_key_used");
}

#[test]
fn product_deletion_preserves_sale_and_stock_history_and_blocks_returns() {
    let fixture = setup();
    let product = create_product(&fixture.db, &fixture.actor, 1_000, 5);
    let sale = checkout_cash(&fixture, &product, 2, 2_000);

    catalog::delete_product(
        &fixture.actor,
        &fixture.db,
        &fixture.hasher,
        FIRST_USER_PASSWORD,
        product.id,
        "obsolete",
    )
    .expect("delete product");

    assert!(catalog::find_product(&fixture.db, product.id).is_err());
    let detail =
        returns::find_sale(&fixture.actor, &fixture.db, sale.sale.id).expect("sale history");
    assert_eq!(detail.items[0].original_product_id, product.id);
    assert!(detail.items[0].product_id.is_none());

    let eligibility =
        returns::eligibility(&fixture.actor, &fixture.db, sale.sale.id, false).unwrap();
    assert_eq!(
        eligibility.denial_key.as_deref(),
        Some("error.product_deleted")
    );
    let request = ReturnRequest {
        sale_id: sale.sale.id,
        items: vec![ReturnSelection {
            sale_item_id: eligibility.lines[0].sale_item_id,
            quantity: 1,
            disposition: ReturnDisposition::Sellable,
        }],
        reason: "return".to_string(),
        note: None,
        receiptless: false,
        monetary_refund_method: None,
    };
    assert_eq!(
        returns::create_return(&fixture.actor, &fixture.db, &request)
            .unwrap_err()
            .key,
        "error.product_deleted"
    );

    let movements =
        inventory::history_for_product(&fixture.actor, &fixture.db, product.id, 10).unwrap();
    assert!(movements
        .iter()
        .any(|movement| movement.product_name == product.name));
    assert_eq!(
        catalog::create_product(
            &fixture.actor,
            &fixture.db,
            NewProduct {
                sku: Some(product.sku.clone()),
                barcode: product.barcode.clone(),
                name: "Recreated".to_string(),
                description: String::new(),
                category_id: None,
                price_minor: 500,
                discount_price_minor: None,
                cost_minor: 100,
                initial_stock: 0,
                reorder_level: 0,
                is_active: true,
            },
        )
        .unwrap_err()
        .key,
        "error.sku_taken"
    );
}

#[test]
fn split_funded_restock_updates_treasury_cost_and_shift_cash() {
    let fixture = setup();
    let product = create_product(&fixture.db, &fixture.actor, 2_000, 0);
    crate::services::treasury::initialize(&fixture.actor, &fixture.db, 5_000).unwrap();
    let purchase_id = crate::services::purchases::restock(
        &fixture.actor,
        &fixture.db,
        &[crate::domain::treasury::PurchaseLineInput {
            product_id: product.id,
            quantity: 2,
            unit_cost_minor: 1_500,
        }],
        &[
            crate::domain::treasury::PurchasePayment {
                source_kind: crate::domain::treasury::PurchaseSourceKind::PosCash,
                amount_minor: 1_000,
            },
            crate::domain::treasury::PurchasePayment {
                source_kind: crate::domain::treasury::PurchaseSourceKind::External,
                amount_minor: 2_000,
            },
        ],
        Some("supplier"),
        None,
    )
    .unwrap();
    assert!(purchase_id > 0);
    let updated = catalog::find_product(&fixture.db, product.id).unwrap();
    assert_eq!(updated.stock_qty, 2);
    assert_eq!(updated.cost_minor, 1_500);
    let summary = crate::services::treasury::summary(&fixture.actor, &fixture.db).unwrap();
    assert_eq!(summary.total_minor(), 4_000);
    let conn = fixture.db.lock().unwrap();
    let shift = crate::data::shifts::current_open(&conn).unwrap().unwrap();
    assert_eq!(
        crate::data::shifts::compute_expected_cash(&conn, shift.id).unwrap(),
        4_000
    );
}

#[test]
fn purchase_header_reconciles_with_exact_line_totals() {
    let fixture = setup();
    let product = create_product(&fixture.db, &fixture.actor, 1_000, 0);
    crate::services::treasury::initialize(&fixture.actor, &fixture.db, 5_000).unwrap();
    let purchase_id = crate::services::purchases::restock(
        &fixture.actor,
        &fixture.db,
        &[
            crate::domain::treasury::PurchaseLineInput {
                product_id: product.id,
                quantity: 1,
                unit_cost_minor: 100,
            },
            crate::domain::treasury::PurchaseLineInput {
                product_id: product.id,
                quantity: 2,
                unit_cost_minor: 200,
            },
        ],
        &[crate::domain::treasury::PurchasePayment {
            source_kind: crate::domain::treasury::PurchaseSourceKind::PosCash,
            amount_minor: 500,
        }],
        None,
        None,
    )
    .unwrap();
    let conn = fixture.db.lock().unwrap();
    let (header, lines, payments): (i64, i64, i64) = conn
        .query_row(
            "SELECT p.total_cost_minor,
                    (SELECT SUM(total_cost_minor) FROM stock_purchase_lines WHERE purchase_id = p.id),
                    (SELECT SUM(amount_minor) FROM stock_purchase_payments WHERE purchase_id = p.id)
             FROM stock_purchases p WHERE p.id = ?1",
            [purchase_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(header, 500);
    assert_eq!(lines, header);
    assert_eq!(payments, header);
}

#[test]
fn damaged_return_is_refunded_without_restocking() {
    let fixture = setup();
    let product = create_product(&fixture.db, &fixture.actor, 1_000, 5);
    let sale = checkout_cash(&fixture, &product, 2, 2_000);
    let eligibility =
        returns::eligibility(&fixture.actor, &fixture.db, sale.sale.id, false).unwrap();
    let request = ReturnRequest {
        sale_id: sale.sale.id,
        items: vec![ReturnSelection {
            sale_item_id: eligibility.lines[0].sale_item_id,
            quantity: 1,
            disposition: ReturnDisposition::Damaged,
        }],
        reason: "damaged".to_string(),
        note: None,
        receiptless: false,
        monetary_refund_method: None,
    };
    let detail = returns::create_return(&fixture.actor, &fixture.db, &request).unwrap();
    assert_eq!(detail.items[0].disposition, ReturnDisposition::Damaged);
    assert_eq!(
        catalog::find_product(&fixture.db, product.id)
            .unwrap()
            .stock_qty,
        3
    );
    let movements =
        inventory::history_for_product(&fixture.actor, &fixture.db, product.id, 20).unwrap();
    assert_eq!(
        movements
            .iter()
            .filter(|movement| movement.movement_type == crate::data::stock::MovementType::Return)
            .count(),
        0
    );

    let eligibility =
        returns::eligibility(&fixture.actor, &fixture.db, sale.sale.id, false).unwrap();
    returns::create_return(
        &fixture.actor,
        &fixture.db,
        &ReturnRequest {
            sale_id: sale.sale.id,
            items: vec![ReturnSelection {
                sale_item_id: eligibility.lines[0].sale_item_id,
                quantity: 1,
                disposition: ReturnDisposition::WriteOff,
            }],
            reason: "written off".to_string(),
            note: None,
            receiptless: false,
            monetary_refund_method: None,
        },
    )
    .unwrap();
    // Two units cost 1,000 total and neither came back into inventory.
    assert_eq!(
        reports::profit(&fixture.actor, &fixture.db, 0, i64::MAX, None).unwrap(),
        -1_000
    );
}

#[test]
fn customer_merge_moves_debts_without_touching_the_ledger() {
    let fixture = setup();
    let product = create_product(&fixture.db, &fixture.actor, 1_000, 10);
    let first = crate::services::debts::create_customer(&fixture.actor, &fixture.db, "First", None)
        .unwrap();
    let second =
        crate::services::debts::create_customer(&fixture.actor, &fixture.db, "Second", None)
            .unwrap();
    let sale = checkout::checkout(
        &fixture.actor,
        &fixture.db,
        &CheckoutRequest {
            cart: cart_for(&product, 2),
            payment_method: PaymentMethod::Credit,
            cash_received_minor: None,
            offer_discount_minor: 0,
            offer_note: None,
            credit: Some(crate::domain::sale::CreditSaleRequest {
                customer_id: Some(first.id),
                system_user_id: None,
                new_customer_name: None,
                deposit_amount_minor: 0,
                deposit_method: None,
                cash_received_minor: None,
                due_at: None,
                note: None,
                client_operation_id: "merge-credit".to_string(),
            }),
        },
    )
    .unwrap();
    let debt_id = sale.debt.as_ref().unwrap().id;
    let before = crate::services::debts::detail(&fixture.actor, &fixture.db, debt_id)
        .unwrap()
        .entries;
    let moved =
        crate::services::debts::merge_customers(&fixture.actor, &fixture.db, first.id, second.id)
            .unwrap();
    assert_eq!(moved, 1);
    let after = crate::services::debts::detail(&fixture.actor, &fixture.db, debt_id).unwrap();
    // Merging is an identity alias: the debt keeps its immutable origin.
    assert_eq!(after.debt.customer_id, first.id);
    assert_eq!(after.entries, before);
    let (target, statement_debts, _) =
        crate::services::debts::customer_statement(&fixture.actor, &fixture.db, second.id).unwrap();
    assert_eq!(target.id, second.id);
    assert!(statement_debts.iter().any(|debt| debt.id == debt_id));
    let balances =
        crate::services::debts::customers_with_balance(&fixture.actor, &fixture.db, "").unwrap();
    let target_balance = balances
        .iter()
        .find(|(customer, _)| customer.id == second.id)
        .map(|(_, balance)| *balance)
        .unwrap();
    assert_eq!(target_balance, sale.sale.total_minor);
    assert!(balances.iter().all(|(customer, _)| customer.id != first.id));
}

#[test]
fn category_deletion_removes_products_but_preserves_sales_and_ledger() {
    let fixture = setup();
    let category = catalog::create_category(&fixture.actor, &fixture.db, "Disposable").unwrap();
    let make = |name: &str| NewProduct {
        sku: None,
        barcode: None,
        name: name.to_string(),
        description: String::new(),
        category_id: Some(category.id),
        price_minor: 1_000,
        discount_price_minor: None,
        cost_minor: 500,
        initial_stock: 5,
        reorder_level: 1,
        is_active: true,
    };
    let first = catalog::create_product(&fixture.actor, &fixture.db, make("First")).unwrap();
    let second = catalog::create_product(&fixture.actor, &fixture.db, make("Second")).unwrap();
    let sale = checkout_cash(&fixture, &first, 2, 2_000);

    let deleted = catalog::delete_category(
        &fixture.actor,
        &fixture.db,
        &fixture.hasher,
        FIRST_USER_PASSWORD,
        category.id,
        "test cleanup",
    )
    .expect("delete category");
    assert_eq!(deleted, 2);
    assert!(catalog::list_categories(&fixture.db, true)
        .unwrap()
        .iter()
        .all(|item| item.id != category.id));
    assert!(catalog::find_product(&fixture.db, first.id).is_err());
    assert!(catalog::find_product(&fixture.db, second.id).is_err());

    let detail = returns::find_sale(&fixture.actor, &fixture.db, sale.sale.id).unwrap();
    assert_eq!(detail.items.len(), 1);
    assert!(detail.items[0].product_id.is_none());
    assert_eq!(detail.items[0].original_product_id, first.id);
    let movements =
        inventory::history_for_product(&fixture.actor, &fixture.db, first.id, 50).unwrap();
    assert!(movements
        .iter()
        .any(|movement| movement.movement_type == crate::data::stock::MovementType::Deletion));
}

#[test]
fn credit_sale_deposit_installments_and_returns_reconcile() {
    let fixture = setup();
    let product = create_product(&fixture.db, &fixture.actor, 1_000, 10);
    let credit = crate::domain::sale::CreditSaleRequest {
        customer_id: None,
        system_user_id: None,
        new_customer_name: Some("Walk-in debtor".to_string()),
        deposit_amount_minor: 1_000,
        deposit_method: Some(PaymentMethod::Cash),
        cash_received_minor: Some(1_000),
        due_at: None,
        note: None,
        client_operation_id: "credit-op-1".to_string(),
    };
    let sale = checkout::checkout(
        &fixture.actor,
        &fixture.db,
        &CheckoutRequest {
            cart: cart_for(&product, 4),
            payment_method: PaymentMethod::Credit,
            cash_received_minor: None,
            offer_discount_minor: 0,
            offer_note: None,
            credit: Some(credit),
        },
    )
    .expect("credit sale");
    assert_eq!(sale.sale.total_minor, 4_000);
    assert_eq!(sale.debt.as_ref().unwrap().outstanding_minor, 3_000);

    let debt_id = sale.debt.as_ref().unwrap().id;
    crate::services::debts::pay(
        &fixture.actor,
        &fixture.db,
        debt_id,
        1_500,
        PaymentMethod::Cash,
        Some(1_500),
        "pay-1",
    )
    .expect("installment");
    assert_eq!(
        crate::services::debts::detail(&fixture.actor, &fixture.db, debt_id)
            .unwrap()
            .debt
            .outstanding_minor,
        1_500
    );
    assert_eq!(
        crate::services::debts::pay(
            &fixture.actor,
            &fixture.db,
            debt_id,
            2_000,
            PaymentMethod::Cash,
            Some(2_000),
            "pay-over"
        )
        .unwrap_err()
        .key,
        "error.debt_overpayment"
    );

    let eligibility =
        returns::eligibility(&fixture.actor, &fixture.db, sale.sale.id, false).unwrap();
    let request = ReturnRequest {
        sale_id: sale.sale.id,
        items: vec![ReturnSelection {
            sale_item_id: eligibility.lines[0].sale_item_id,
            quantity: 1,
            disposition: ReturnDisposition::Sellable,
        }],
        reason: "partial return".to_string(),
        note: None,
        receiptless: false,
        monetary_refund_method: Some(PaymentMethod::Cash),
    };
    returns::create_return(&fixture.actor, &fixture.db, &request).expect("debt-first return");
    assert_eq!(
        crate::services::debts::detail(&fixture.actor, &fixture.db, debt_id)
            .unwrap()
            .debt
            .outstanding_minor,
        500
    );

    crate::services::debts::pay(
        &fixture.actor,
        &fixture.db,
        debt_id,
        500,
        PaymentMethod::Cash,
        Some(500),
        "pay-final",
    )
    .expect("settle");
    let eligibility =
        returns::eligibility(&fixture.actor, &fixture.db, sale.sale.id, false).unwrap();
    let refund_request = ReturnRequest {
        sale_id: sale.sale.id,
        items: vec![ReturnSelection {
            sale_item_id: eligibility.lines[0].sale_item_id,
            quantity: 1,
            disposition: ReturnDisposition::Sellable,
        }],
        reason: "paid return".to_string(),
        note: None,
        receiptless: false,
        monetary_refund_method: Some(PaymentMethod::Cash),
    };
    let refund = returns::create_return(&fixture.actor, &fixture.db, &refund_request)
        .expect("monetary refund after settlement");
    assert!(refund.settlements.iter().any(|settlement| settlement.kind
        == crate::domain::returns::ReturnSettlementKind::Cash
        && settlement.amount_minor == 1_000));
    assert_eq!(
        crate::services::debts::detail(&fixture.actor, &fixture.db, debt_id)
            .unwrap()
            .debt
            .outstanding_minor,
        0
    );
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

    let eligibility = returns::eligibility(&fixture.actor, &fixture.db, sale.sale.id, false)
        .expect("eligibility");
    assert_eq!(eligibility.lines.len(), 1);
    assert_eq!(eligibility.lines[0].remaining_quantity, 2);

    let request = ReturnRequest {
        sale_id: sale.sale.id,
        items: vec![ReturnSelection {
            sale_item_id: eligibility.lines[0].sale_item_id,
            quantity: 1,
            disposition: ReturnDisposition::Sellable,
        }],
        reason: "damaged".to_string(),
        note: None,
        receiptless: false,
        monetary_refund_method: None,
    };
    let first =
        returns::create_return(&fixture.actor, &fixture.db, &request).expect("partial return");
    assert_eq!(first.ret.total_minor, 1_000);
    {
        let now = crate::platform::clock::now_ms();
        let conn = fixture.db.lock().unwrap();
        let (net, net_tax) =
            crate::data::sales::net_totals(&conn, now - 60_000, now + 60_000, None).unwrap();
        assert_eq!(net, 1_000);
        assert_eq!(net_tax, 0);
    }
    assert_eq!(
        catalog::find_product(&fixture.db, product.id)
            .unwrap()
            .stock_qty,
        9
    );

    let refreshed =
        returns::lookup_by_receipt(&fixture.actor, &fixture.db, &sale.sale.receipt_no).unwrap();
    assert_eq!(refreshed.sale.status, SaleStatus::PartiallyRefunded);
    assert_eq!(refreshed.items[0].refunded_quantity, 1);

    let second = ReturnRequest {
        items: vec![ReturnSelection {
            sale_item_id: eligibility.lines[0].sale_item_id,
            quantity: 1,
            disposition: ReturnDisposition::Sellable,
        }],
        ..request
    };
    let full = returns::create_return(&fixture.actor, &fixture.db, &second).expect("full return");
    assert_eq!(full.ret.total_minor, 1_000);
    assert_eq!(
        catalog::find_product(&fixture.db, product.id)
            .unwrap()
            .stock_qty,
        10
    );
    let refreshed =
        returns::lookup_by_receipt(&fixture.actor, &fixture.db, &sale.sale.receipt_no).unwrap();
    assert_eq!(refreshed.sale.status, SaleStatus::FullyRefunded);

    let duplicate = returns::create_return(&fixture.actor, &fixture.db, &second);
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
            offer_discount_minor: 0,
            offer_note: None,
            credit: None,
        },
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
fn cashier_cannot_make_late_or_undated_returns_but_admin_can() {
    let mut fixture = setup();
    let product = create_product(&fixture.db, &fixture.actor, 1_000, 5);

    let (second_user, temporary) = users::create(
        &fixture.actor,
        &fixture.db,
        &fixture.hasher,
        "sara",
        "Front Desk",
        Role::Cashier,
    )
    .expect("create second user");
    auth::complete_forced_change(
        &fixture.db,
        &fixture.hasher,
        second_user.id,
        SECOND_USER_PASSWORD,
        SECOND_USER_PASSWORD,
        "sara",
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
    .expect("close first shift");

    assert!(!temporary.is_empty());

    let session = match auth::login(
        &fixture.db,
        &fixture.hasher,
        "sara",
        SECOND_USER_PASSWORD,
        0,
    )
    .expect("second user login")
    {
        LoginOutcome::LoggedIn(session) => session,
        other => panic!("unexpected login outcome: {other:?}"),
    };
    let second_actor = Actor::new(
        session.user.id,
        Some(session.shift.as_ref().expect("second shift").id),
    );
    fixture.actor = second_actor;
    {
        let conn = fixture.db.lock().unwrap();
        crate::data::settings::upsert(
            &conn,
            "return_window_days",
            "0",
            None,
            crate::platform::clock::now_ms(),
        )
        .unwrap();
    }

    let sale = checkout_cash(&fixture, &product, 1, 1_000);
    std::thread::sleep(std::time::Duration::from_millis(10));

    let eligibility =
        returns::eligibility(&second_actor, &fixture.db, sale.sale.id, true).expect("eligibility");
    assert!(eligibility.is_late);
    assert!(eligibility.is_receiptless);

    let request = ReturnRequest {
        sale_id: sale.sale.id,
        items: vec![ReturnSelection {
            sale_item_id: eligibility.lines[0].sale_item_id,
            quantity: 1,
            disposition: ReturnDisposition::Sellable,
        }],
        reason: "late receiptless return".to_string(),
        note: None,
        receiptless: true,
        monetary_refund_method: None,
    };

    let denied = returns::create_return(&second_actor, &fixture.db, &request).unwrap_err();
    assert_eq!(denied.key, "error.return_late");

    let second_session_user = session.user.clone();
    let second_shift_id = session.shift.as_ref().expect("second shift").id;
    auth::close_current_shift(
        &fixture.db,
        &second_session_user,
        second_shift_id,
        Some(0),
        None,
        crate::domain::shift::END_REASON_LOGOUT,
    )
    .expect("close cashier shift");
    let admin_session = match auth::login(
        &fixture.db,
        &fixture.hasher,
        "ahmed",
        FIRST_USER_PASSWORD,
        0,
    )
    .expect("admin login")
    {
        LoginOutcome::LoggedIn(session) => session,
        other => panic!("unexpected login outcome: {other:?}"),
    };
    let admin_actor = Actor::new(
        admin_session.user.id,
        Some(admin_session.shift.as_ref().expect("admin shift").id),
    );
    let completed =
        returns::create_return(&admin_actor, &fixture.db, &request).expect("admin late return");
    assert_eq!(completed.ret.processed_by, admin_actor.user_id);
}

#[test]
fn user_cannot_deactivate_self() {
    let fixture = setup();
    let deactivate = users::set_active(&fixture.actor, &fixture.db, fixture.user.id, false);
    assert_eq!(deactivate.unwrap_err().key, "error.self_deactivate");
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
            "INSERT INTO stock_movements(original_product_id, product_id, product_name_snapshot,
                product_sku_snapshot, delta, balance_after, movement_type, actor_id, created_at)
             VALUES (?1, ?1, ?2, ?3, -20, 0, 'adjustment', ?4, 0)",
            rusqlite::params![product.id, product.name, product.sku, fixture.user.id],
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
    let fixture = setup();
    {
        let conn = fixture.db.lock().unwrap();
        let now = crate::platform::clock::now_ms();
        crate::data::settings::upsert(&conn, "tax_enabled", "true", None, now).unwrap();
        crate::data::settings::upsert(&conn, "tax_rate_bps", "1400", None, now).unwrap();
        crate::data::settings::upsert(&conn, "tax_inclusive", "false", None, now).unwrap();
    }
    let product = create_product(&fixture.db, &fixture.actor, 10_000, 5);

    let sale = checkout_cash(&fixture, &product, 2, 30_000);
    assert_eq!(
        reports::profit(&fixture.actor, &fixture.db, 0, i64::MAX, None).unwrap(),
        10_000
    );

    let eligibility =
        returns::eligibility(&fixture.actor, &fixture.db, sale.sale.id, false).unwrap();
    let request = ReturnRequest {
        sale_id: sale.sale.id,
        items: vec![ReturnSelection {
            sale_item_id: eligibility.lines[0].sale_item_id,
            quantity: 1,
            disposition: ReturnDisposition::Sellable,
        }],
        reason: "refund".to_string(),
        note: None,
        receiptless: false,
        monetary_refund_method: None,
    };
    returns::create_return(&fixture.actor, &fixture.db, &request).unwrap();
    // 50% refunded yields exactly 50% of the initial profit.
    assert_eq!(
        reports::profit(&fixture.actor, &fixture.db, 0, i64::MAX, None).unwrap(),
        5_000
    );
    returns::create_return(&fixture.actor, &fixture.db, &request).unwrap();
    assert_eq!(
        reports::profit(&fixture.actor, &fixture.db, 0, i64::MAX, None).unwrap(),
        0
    );

    // Tax-inclusive variant: a full refund must also zero the profit.
    let inclusive = setup();
    {
        let conn = inclusive.db.lock().unwrap();
        let now = crate::platform::clock::now_ms();
        crate::data::settings::upsert(&conn, "tax_enabled", "true", None, now).unwrap();
        crate::data::settings::upsert(&conn, "tax_rate_bps", "1400", None, now).unwrap();
        crate::data::settings::upsert(&conn, "tax_inclusive", "true", None, now).unwrap();
    }
    let product = create_product(&inclusive.db, &inclusive.actor, 10_000, 5);
    let sale = checkout_cash(&inclusive, &product, 1, 10_000);
    assert!(reports::profit(&inclusive.actor, &inclusive.db, 0, i64::MAX, None).unwrap() > 0);
    let eligibility =
        returns::eligibility(&inclusive.actor, &inclusive.db, sale.sale.id, false).unwrap();
    let request = ReturnRequest {
        sale_id: sale.sale.id,
        items: vec![ReturnSelection {
            sale_item_id: eligibility.lines[0].sale_item_id,
            quantity: 1,
            disposition: ReturnDisposition::Sellable,
        }],
        reason: "refund".to_string(),
        note: None,
        receiptless: false,
        monetary_refund_method: None,
    };
    returns::create_return(&inclusive.actor, &inclusive.db, &request).unwrap();
    assert_eq!(
        reports::profit(&inclusive.actor, &inclusive.db, 0, i64::MAX, None).unwrap(),
        0
    );
}

// AUD-03: report totals honor `cashier_id` and are not truncated Rust sums.
#[test]
fn report_totals_filter_by_cashier_id_and_use_sql_totals() {
    let fixture = setup();
    let db = &fixture.db;
    let user1 = fixture.actor.user_id;
    let shift_id = fixture.actor.shift_id.expect("shift");
    let user2 = {
        let conn = db.lock().unwrap();
        crate::data::users::insert(
            &conn,
            crate::data::users::NewUser {
                username: "second",
                display_name: "Second",
                role: Role::Admin,
                password_hash: "x",
                must_change_password: false,
                created_by: Some(user1),
            },
            crate::platform::clock::now_ms(),
        )
        .unwrap()
    };
    let now = crate::platform::clock::now_ms();

    let product = create_product(db, &fixture.actor, 10_000, 5);
    let insert_sale = |receipt: &str, cashier_id: i64, total: i64, cost: i64| {
        let conn = db.lock().unwrap();
        let sale_id = crate::data::sales::insert(
            &conn,
            &crate::data::sales::SaleInsert {
                receipt_no: receipt,
                shift_id,
                cashier_id,
                subtotal_minor: total,
                discount_total_minor: 0,
                tax_total_minor: 0,
                total_minor: total,
                payment_method: crate::domain::sale::PaymentMethod::Cash,
                cash_received_minor: Some(total),
                change_minor: Some(0),
                return_window_days: 14,
                return_deadline_at: None,
                tax_rate_bps: 0,
                tax_inclusive: false,
                created_at: now,
                offer_discount_minor: 0,
                offer_note: None,
                offered_by_user_id: None,
            },
        )
        .unwrap();
        crate::data::sales::insert_item(
            &conn,
            sale_id,
            &crate::domain::sale::PricedLine {
                product_id: product.id,
                name: "P".to_string(),
                sku: "S".to_string(),
                unit_price_minor: total,
                discount_minor: 0,
                quantity: 1,
                base_minor: total,
                tax_minor: 0,
                final_amount_minor: total,
                cost_minor: cost,
            },
            0,
        )
        .unwrap();
        sale_id
    };

    // user1 sells 100.00 (cost 40.00); user2 sells 50.00 (cost 20.00).
    let sale1 = insert_sale("R1", user1, 10_000, 4_000);
    let _sale2 = insert_sale("R2", user2, 5_000, 2_000);

    // returns processed by different users
    {
        let conn = db.lock().unwrap();
        crate::data::returns::insert(
            &conn,
            &crate::data::returns::ReturnInsert {
                return_no: "RET-1",
                sale_id: sale1,
                shift_id,
                processed_by: user1,
                reason: "x",
                total_minor: 1_000,
                payment_method: crate::domain::sale::PaymentMethod::Cash,
                note: None,
                created_at: now,
            },
        )
        .unwrap();
        crate::data::returns::insert(
            &conn,
            &crate::data::returns::ReturnInsert {
                return_no: "RET-2",
                sale_id: sale1,
                shift_id,
                processed_by: user2,
                reason: "x",
                total_minor: 500,
                payment_method: crate::domain::sale::PaymentMethod::Cash,
                note: None,
                created_at: now,
            },
        )
        .unwrap();
    }

    let conn = db.lock().unwrap();
    let from = now - 60_000;
    let to = now + 60_000;

    // gross totals: store-wide vs per-user
    assert_eq!(
        crate::data::sales::range_totals(&conn, from, to, None)
            .unwrap()
            .1,
        15_000
    );
    assert_eq!(
        crate::data::sales::range_totals(&conn, from, to, Some(user1))
            .unwrap()
            .1,
        10_000
    );
    assert_eq!(
        crate::data::sales::range_totals(&conn, from, to, Some(user2))
            .unwrap()
            .1,
        5_000
    );
    // user with no sales -> zeros, NOT store-wide totals
    assert_eq!(
        crate::data::sales::range_totals(&conn, from, to, Some(99_999))
            .unwrap()
            .1,
        0
    );

    // profit honors cashier filter
    assert_eq!(
        crate::data::sales::profit_range(&conn, from, to, None).unwrap(),
        9_000
    );
    assert_eq!(
        crate::data::sales::profit_range(&conn, from, to, Some(user1)).unwrap(),
        6_000
    );
    assert_eq!(
        crate::data::sales::profit_range(&conn, from, to, Some(user2)).unwrap(),
        3_000
    );

    // returns honor cashier filter (processed_by)
    assert_eq!(
        crate::data::returns::range_total(&conn, from, to, None)
            .unwrap()
            .1,
        1_500
    );
    assert_eq!(
        crate::data::returns::range_total(&conn, from, to, Some(user1))
            .unwrap()
            .1,
        1_000
    );
    assert_eq!(
        crate::data::returns::range_total(&conn, from, to, Some(user2))
            .unwrap()
            .1,
        500
    );
}

// AUD-05: integer overflow returns error.numeric_overflow, not silent clamp.
#[test]
fn integer_overflow_returns_numeric_overflow_not_clamped() {
    let fixture = setup();
    let db = &fixture.db;
    let conn = db.lock().unwrap();
    // near-overflow product triggers SUM(a*b) overflow
    conn.execute(
        "INSERT INTO products(sku, name, price_minor, cost_minor, stock_qty, reorder_level, is_active, created_at, updated_at, search_text)
         VALUES ('OVF', 'Overflow', 1, ?1, ?1, 0, 1, 0, 0, 'overflow')",
        rusqlite::params![i64::MAX],
    )
    .unwrap();
    let result = crate::data::products::valuation(&conn);
    assert_eq!(result.unwrap_err().key, "error.numeric_overflow");
}

// AUD-07: receiptless return can search recent refundable sales; blank query
// lists recent; matching by product/SKU/cashier/receipt.
#[test]
fn returns_search_sales_blank_and_field_matching() {
    let fixture = setup();
    let product = create_product(&fixture.db, &fixture.actor, 1_000, 5);
    let _sale = checkout_cash(&fixture, &product, 1, 1_000);
    let actor = &fixture.actor;

    // blank query -> recent refundable sales
    let recent = returns::search_sales(actor, &fixture.db, "").unwrap();
    assert_eq!(recent.len(), 1);

    // match by product name
    let by_name = returns::search_sales(actor, &fixture.db, "Test Product").unwrap();
    assert_eq!(by_name.len(), 1);
    // match by SKU
    let by_sku = returns::search_sales(actor, &fixture.db, &product.sku).unwrap();
    assert_eq!(by_sku.len(), 1);
    // match by cashier display name
    let by_cashier = returns::search_sales(actor, &fixture.db, "Ahmed").unwrap();
    assert_eq!(by_cashier.len(), 1);
    // match by receipt number
    let receipt = recent[0].receipt_no.clone();
    let by_receipt = returns::search_sales(actor, &fixture.db, &receipt).unwrap();
    assert_eq!(by_receipt.len(), 1);
    // no match
    assert!(returns::search_sales(actor, &fixture.db, "zzz-nope")
        .unwrap()
        .is_empty());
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
    let eligibility =
        returns::eligibility(&fixture.actor, &fixture.db, sale.sale.id, false).unwrap();
    let request = ReturnRequest {
        sale_id: sale.sale.id,
        items: vec![ReturnSelection {
            sale_item_id: eligibility.lines[0].sale_item_id,
            quantity: 1,
            disposition: ReturnDisposition::Sellable,
        }],
        reason: "refund".to_string(),
        note: None,
        receiptless: false,
        monetary_refund_method: None,
    };
    let ret = returns::create_return(&fixture.actor, &fixture.db, &request).unwrap();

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
            auth::unlock(&fixture.db, &fixture.hasher, &fixture.user, "WrongPass123").unwrap_err();
        assert_eq!(failure.key, "auth.wrong_password");
    }
    // The 6th attempt is locked out even with the correct password.
    let locked = auth::unlock(
        &fixture.db,
        &fixture.hasher,
        &fixture.user,
        FIRST_USER_PASSWORD,
    )
    .unwrap_err();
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
        FIRST_USER_PASSWORD,
    )
    .unwrap_err();
    assert_eq!(locked.key, "auth.locked");
}

#[test]
fn forced_password_change_rejects_same_temporary_password() {
    let fixture = setup();
    let (second_user, temporary) = users::create(
        &fixture.actor,
        &fixture.db,
        &fixture.hasher,
        "sara",
        "Front Desk",
        Role::Cashier,
    )
    .unwrap();
    let failure = auth::complete_forced_change(
        &fixture.db,
        &fixture.hasher,
        second_user.id,
        &temporary,
        &temporary,
        "sara",
    )
    .unwrap_err();
    assert_eq!(failure.key, "error.password_same_as_old");
}

#[test]
fn stale_actor_is_rejected_after_deactivation() {
    let fixture = setup();
    let (other, temporary) = users::create(
        &fixture.actor,
        &fixture.db,
        &fixture.hasher,
        "user_two",
        "Second User",
        Role::Admin,
    )
    .unwrap();
    let other = auth::complete_forced_change(
        &fixture.db,
        &fixture.hasher,
        other.id,
        "OtherPass123",
        "OtherPass123",
        "user_two",
    )
    .unwrap();
    assert!(!temporary.is_empty());
    let stale = Actor::new(other.id, None);

    users::set_active(&fixture.actor, &fixture.db, other.id, false).unwrap();
    let failure = create_product_result(&fixture.db, &stale);
    assert_eq!(failure.unwrap_err().key, "auth.inactive");
    let unlock = auth::unlock(&fixture.db, &fixture.hasher, &other, "OtherPass123");
    assert_eq!(unlock.unwrap_err().key, "auth.inactive");
    let language = crate::services::settings::set_language(&fixture.db, Some(&stale), "en");
    assert_eq!(language.unwrap_err().key, "auth.inactive");
}

fn create_product_result(db: &Db, actor: &Actor) -> crate::domain::errors::AppResult<Product> {
    catalog::create_product(
        actor,
        db,
        NewProduct {
            sku: None,
            barcode: None,
            name: "Stale Actor Product".to_string(),
            description: String::new(),
            category_id: None,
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
            offer_discount_minor: 0,
            offer_note: None,
            credit: None,
        },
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
fn backup_restore_round_trip_restores_data_and_preserves_a_safety_copy() {
    let fixture = setup();
    let product = create_product(&fixture.db, &fixture.actor, 1_000, 10);
    let root = std::path::PathBuf::from("target")
        .join(format!("backup-restore-round-trip-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let paths = crate::platform::paths::Paths {
        data_dir: root.clone(),
        db_path: root.join("unused.sqlite3"),
        backup_dir: root.join("backups"),
        log_dir: root.join("logs"),
        lock_path: root.join(".haseb.lock"),
    };
    let source = crate::services::backup::create_backup(
        &fixture.db,
        &fixture.settings,
        &paths,
        "integration",
        Some(fixture.user.id),
        fixture.actor.shift_id,
    )
    .unwrap();
    inventory::adjust(
        &fixture.actor,
        &fixture.db,
        product.id,
        5,
        "post-backup change",
        crate::data::stock::MovementType::Adjustment,
    )
    .unwrap();

    let safety = crate::services::backup::restore(
        &fixture.actor,
        &fixture.db,
        &fixture.hasher,
        &fixture.settings,
        &paths,
        &source,
        FIRST_USER_PASSWORD,
    )
    .unwrap();
    crate::services::backup::validate(&safety).unwrap();
    {
        let conn = fixture.db.lock().unwrap();
        let stock: i64 = conn
            .query_row(
                "SELECT stock_qty FROM products WHERE id = ?1",
                [product.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stock, 10);
        let restore_audits: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM audit_events WHERE action = 'backup_restored'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        // The audit row is written after the restart, not into the DB being
        // replaced by the restore.
        assert_eq!(restore_audits, 0);
    }
    crate::services::backup::flush_pending_restore_audit(&fixture.db, &paths).unwrap();
    {
        let conn = fixture.db.lock().unwrap();
        let restore_audits: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM audit_events WHERE action = 'backup_restored'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(restore_audits, 1);
    }

    // Simulate the mandatory process restart's stale-shift recovery.
    let closed = fixture
        .db
        .txn(|tx| crate::data::shifts::close_stale(tx, crate::platform::clock::now_ms()))
        .unwrap();
    assert_eq!(closed.len(), 1);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn numeric_overflow_rolls_back_checkout_and_stock_adjustment() {
    let fixture = setup();
    let product = create_product(&fixture.db, &fixture.actor, i64::MAX, 2);
    let failure = checkout::checkout(
        &fixture.actor,
        &fixture.db,
        &CheckoutRequest {
            cart: cart_for(&product, 2),
            payment_method: PaymentMethod::Cash,
            cash_received_minor: Some(i64::MAX),
            offer_discount_minor: 0,
            offer_note: None,
            credit: None,
        },
    )
    .unwrap_err();
    assert_eq!(failure.key, "error.numeric_overflow");

    let failure = inventory::adjust(
        &fixture.actor,
        &fixture.db,
        product.id,
        i64::MAX,
        "overflow",
        crate::data::stock::MovementType::Adjustment,
    )
    .unwrap_err();
    assert_eq!(failure.key, "error.numeric_overflow");

    let conn = fixture.db.lock().unwrap();
    let stock: i64 = conn
        .query_row(
            "SELECT stock_qty FROM products WHERE id = ?1",
            [product.id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(stock, 2);
    let sales: i64 = conn
        .query_row("SELECT COUNT(*) FROM sales", [], |row| row.get(0))
        .unwrap();
    let movements: i64 = conn
        .query_row("SELECT COUNT(*) FROM stock_movements", [], |row| row.get(0))
        .unwrap();
    assert_eq!(sales, 0);
    assert_eq!(movements, 1);
}

#[test]
fn virtual_dom_renders_auth_split_and_lock_overlay_without_untranslated_keys_or_logout_loophole() {
    use dioxus::prelude::*;

    fn harness() -> Element {
        use_context_provider(|| crate::app::AppState::new_for_test(Settings::default(), true));
        rsx! {
            crate::views::shell::AuthSplit { title_key: "login_title",
                div { "login form" }
            }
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

#[test]
fn recovery_reset_only_closes_the_recovered_users_shift() {
    let fixture = setup();
    let original_shift_id = fixture.actor.require_shift().unwrap();
    let (other, _temporary) = users::create(
        &fixture.actor,
        &fixture.db,
        &fixture.hasher,
        "recovery_user",
        "Recovery User",
        Role::Cashier,
    )
    .unwrap();
    auth::complete_forced_change(
        &fixture.db,
        &fixture.hasher,
        other.id,
        SECOND_USER_PASSWORD,
        SECOND_USER_PASSWORD,
        "recovery_user",
    )
    .unwrap();
    let first_code =
        auth::generate_recovery_code(&fixture.db, &fixture.hasher, other.id, SECOND_USER_PASSWORD)
            .unwrap();

    auth::reset_with_recovery(
        &fixture.db,
        &fixture.hasher,
        "recovery_user",
        &first_code,
        "RecoveredPass123",
        "RecoveredPass123",
    )
    .unwrap();
    {
        let conn = fixture.db.lock().unwrap();
        let open = crate::data::shifts::current_open(&conn)
            .unwrap()
            .expect("original user's shift must remain open");
        assert_eq!(open.id, original_shift_id);
        assert_eq!(open.user_id, fixture.user.id);
    }

    let second_code =
        auth::generate_recovery_code(&fixture.db, &fixture.hasher, other.id, "RecoveredPass123")
            .unwrap();
    auth::close_current_shift(
        &fixture.db,
        &fixture.user,
        original_shift_id,
        None,
        None,
        crate::domain::shift::END_REASON_LOGOUT,
    )
    .unwrap();
    let other_session = match auth::login(
        &fixture.db,
        &fixture.hasher,
        "recovery_user",
        "RecoveredPass123",
        0,
    )
    .unwrap()
    {
        LoginOutcome::LoggedIn(session) => session,
        outcome => panic!("unexpected login outcome: {outcome:?}"),
    };
    let other_shift_id = other_session.shift.as_ref().unwrap().id;

    auth::reset_with_recovery(
        &fixture.db,
        &fixture.hasher,
        "recovery_user",
        &second_code,
        "RecoveredAgain123",
        "RecoveredAgain123",
    )
    .unwrap();
    let conn = fixture.db.lock().unwrap();
    assert!(crate::data::shifts::current_open(&conn).unwrap().is_none());
    let closed = crate::data::shifts::find(&conn, other_shift_id)
        .unwrap()
        .unwrap();
    assert_eq!(
        closed.end_reason.as_deref(),
        Some(crate::domain::shift::END_REASON_PASSWORD_RESET)
    );
}

#[test]
fn temporary_password_cannot_force_end_a_shift_and_shift_close_checks_ownership() {
    let fixture = setup();
    let shift_id = fixture.actor.require_shift().unwrap();
    let (other, temporary) = users::create(
        &fixture.actor,
        &fixture.db,
        &fixture.hasher,
        "temporary_user",
        "Temporary User",
        Role::Admin,
    )
    .unwrap();

    let forced =
        auth::force_end_active_shift(&fixture.db, &fixture.hasher, "temporary_user", &temporary);
    assert_eq!(forced.unwrap_err().key, "must_change_password");

    let other = auth::complete_forced_change(
        &fixture.db,
        &fixture.hasher,
        other.id,
        SECOND_USER_PASSWORD,
        SECOND_USER_PASSWORD,
        "temporary_user",
    )
    .unwrap();
    let wrong_owner = auth::close_current_shift(
        &fixture.db,
        &other,
        shift_id,
        None,
        None,
        crate::domain::shift::END_REASON_LOGOUT,
    );
    assert_eq!(wrong_owner.unwrap_err().key, "error.shift_mismatch");
    let conn = fixture.db.lock().unwrap();
    assert_eq!(
        crate::data::shifts::current_open(&conn)
            .unwrap()
            .unwrap()
            .user_id,
        fixture.user.id
    );
}

#[test]
fn auth_routes_are_canonical_for_every_session_stage() {
    use crate::routes::Route;
    use crate::views::shell::auth_route_target;

    assert_eq!(
        auth_route_target(&Route::Login {}, false, false, false),
        Some(Route::Setup {})
    );
    assert_eq!(
        auth_route_target(&Route::Forgot {}, false, false, false),
        Some(Route::Setup {})
    );
    assert_eq!(
        auth_route_target(&Route::Setup {}, false, false, false),
        None
    );
    assert_eq!(
        auth_route_target(&Route::Setup {}, true, false, false),
        Some(Route::Login {})
    );
    assert_eq!(
        auth_route_target(&Route::ChangePassword {}, true, false, false),
        Some(Route::Login {})
    );
    assert_eq!(
        auth_route_target(&Route::Login {}, true, false, false),
        None
    );
    assert_eq!(
        auth_route_target(&Route::Forgot {}, true, false, false),
        None
    );
    assert_eq!(
        auth_route_target(&Route::Login {}, true, false, true),
        Some(Route::ChangePassword {})
    );
    assert_eq!(
        auth_route_target(&Route::ChangePassword {}, true, false, true),
        None
    );
    for route in [
        Route::Setup {},
        Route::Login {},
        Route::Forgot {},
        Route::ChangePassword {},
    ] {
        assert_eq!(
            auth_route_target(&route, true, true, false),
            Some(Route::Dashboard {})
        );
    }
}

#[test]
fn restart_gate_replaces_all_routes_after_restore() {
    use dioxus::prelude::*;

    fn harness() -> Element {
        let mut state =
            use_context_provider(|| crate::app::AppState::new_for_test(Settings::default(), true));
        state.restart_required.set(true);
        rsx! {
            crate::views::shell::RestartGate {
                div { "data-testid": "protected-router-outlet" }
            }
        }
    }

    let mut dom = VirtualDom::new(harness);
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);
    assert!(html.contains("data-testid=\"restart-required\""));
    assert!(!html.contains("data-testid=\"protected-router-outlet\""));
    assert!(!html.contains(">restore_requires_restart<"));
}

#[test]
fn browse_for_sale_filters_by_selected_category() {
    let fixture = setup();
    let energy = catalog::create_category(&fixture.actor, &fixture.db, "Energy drinks").unwrap();
    let snacks = catalog::create_category(&fixture.actor, &fixture.db, "Snacks").unwrap();

    let make = |name: &str, category_id: Option<i64>| NewProduct {
        sku: None,
        barcode: None,
        name: name.to_string(),
        description: String::new(),
        category_id,
        price_minor: 1_000,
        discount_price_minor: None,
        cost_minor: 500,
        initial_stock: 10,
        reorder_level: 1,
        is_active: true,
    };

    catalog::create_product(
        &fixture.actor,
        &fixture.db,
        make("Red Bull", Some(energy.id)),
    )
    .unwrap();
    catalog::create_product(&fixture.actor, &fixture.db, make("Kitkat", Some(snacks.id))).unwrap();
    catalog::create_product(
        &fixture.actor,
        &fixture.db,
        make("Doritos", Some(snacks.id)),
    )
    .unwrap();

    let energy_items = catalog::browse_for_sale(&fixture.db, Some(energy.id), 48).unwrap();
    assert_eq!(energy_items.len(), 1);
    assert_eq!(energy_items[0].name, "Red Bull");

    let snacks_items = catalog::browse_for_sale(&fixture.db, Some(snacks.id), 48).unwrap();
    assert_eq!(snacks_items.len(), 2);
    assert!(snacks_items.iter().all(|p| p.name != "Red Bull"));

    let all_items = catalog::browse_for_sale(&fixture.db, None, 48).unwrap();
    assert_eq!(all_items.len(), 3);
}

#[test]
fn password_reuse_is_rejected_and_password_change_clears_all_throttles() {
    let fixture = setup();
    let failure = auth::change_credentials(
        &fixture.db,
        &fixture.hasher,
        fixture.user.id,
        CredentialChange {
            current_password: FIRST_USER_PASSWORD.to_string(),
            new_password: Some(FIRST_USER_PASSWORD.to_string()),
            confirm_password: Some(FIRST_USER_PASSWORD.to_string()),
            ..CredentialChange::default()
        },
    )
    .unwrap_err();
    assert_eq!(failure.key, "error.password_same_as_old");

    // A real change must also clear the login throttle that was previously
    // scoped to the old username.
    {
        let conn = fixture.db.lock().unwrap();
        for _ in 0..5 {
            crate::data::users::record_throttle_failure(
                &conn,
                &format!("login:{}", fixture.user.username),
                crate::platform::clock::now_ms(),
                5,
                60,
            )
            .unwrap();
        }
        assert!(crate::data::users::is_locked(
            &conn,
            &format!("login:{}", fixture.user.username),
            crate::platform::clock::now_ms()
        )
        .unwrap());
    }
    auth::change_credentials(
        &fixture.db,
        &fixture.hasher,
        fixture.user.id,
        CredentialChange {
            current_password: FIRST_USER_PASSWORD.to_string(),
            new_password: Some("BrandNewPass123".to_string()),
            confirm_password: Some("BrandNewPass123".to_string()),
            ..CredentialChange::default()
        },
    )
    .unwrap();
    {
        let conn = fixture.db.lock().unwrap();
        assert!(!crate::data::users::is_locked(
            &conn,
            &format!("login:{}", fixture.user.username),
            crate::platform::clock::now_ms()
        )
        .unwrap());
        assert!(
            crate::data::users::throttle(&conn, &format!("login:{}", fixture.user.username))
                .unwrap()
                .is_none()
        );
    }
}

#[test]
fn shift_history_respects_the_requested_date_range() {
    let fixture = setup();
    let first_id = {
        let conn = fixture.db.lock().unwrap();
        crate::data::shifts::current_open(&conn)
            .unwrap()
            .expect("first open shift")
            .id
    };
    auth::close_current_shift(
        &fixture.db,
        &fixture.user,
        first_id,
        None,
        None,
        crate::domain::shift::END_REASON_LOGOUT,
    )
    .unwrap();
    let second_id = match auth::login(
        &fixture.db,
        &fixture.hasher,
        "ahmed",
        FIRST_USER_PASSWORD,
        0,
    )
    .unwrap()
    {
        LoginOutcome::LoggedIn(session) => session.shift.expect("second shift").id,
        outcome => panic!("unexpected login outcome: {outcome:?}"),
    };
    {
        let conn = fixture.db.lock().unwrap();
        conn.execute(
            "UPDATE shifts SET started_at = ?1 WHERE id = ?2",
            rusqlite::params![1_000, first_id],
        )
        .unwrap();
        conn.execute(
            "UPDATE shifts SET started_at = ?1 WHERE id = ?2",
            rusqlite::params![2_000, second_id],
        )
        .unwrap();
    }

    let in_range =
        reports::shift_summaries(&fixture.actor, &fixture.db, None, 1_500, 2_500, 50).unwrap();
    assert_eq!(in_range.len(), 1);
    assert_eq!(in_range[0].shift.id, second_id);

    let all = reports::shift_summaries(&fixture.actor, &fixture.db, None, 0, 3_000, 50).unwrap();
    assert_eq!(all.len(), 2);
}
