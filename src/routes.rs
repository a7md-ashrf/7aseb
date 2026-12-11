// The Routable derive emits an unreachable-call artifact in its generated
// matcher; this narrow module-level allow covers only that macro output.
#![allow(unreachable_code)]

use dioxus::prelude::*;

use crate::views;
use crate::views::shell::{AppLayout, AuthLayout};

/// Application routes. Auth routes use a branded split layout; everything
/// else uses the application shell.
#[derive(Debug, Clone, Routable, PartialEq)]
#[rustfmt::skip]
pub enum Route {
    #[layout(AuthLayout)]
        #[route("/setup")]
        Setup {},
        #[route("/login")]
        Login {},
        #[route("/forgot")]
        Forgot {},
        #[route("/change-password")]
        ChangePassword {},
    #[end_layout]
    #[layout(AppLayout)]
        #[route("/")]
        Sell {},
        #[route("/returns")]
        Returns {},
        #[route("/shift")]
        ShiftPage {},
        #[route("/account")]
        Account {},
        #[route("/dashboard")]
        Dashboard {},
        #[route("/products")]
        Products {},
        #[route("/products/new")]
        ProductNew {},
        #[route("/products/:id")]
        ProductEdit { id: i64 },
        #[route("/categories")]
        Categories {},
        #[route("/inventory")]
        Inventory {},
        #[route("/stock-authorizations")]
        StockAuthorizationPage {},
        #[route("/treasury")]
        TreasuryPage {},
        #[route("/sales")]
        Sales {},
        #[route("/sales/:id")]
        SaleDetailPage { id: i64 },
        #[route("/customers")]
        CustomersPage {},
        #[route("/customers/:id")]
        CustomerDetailPage { id: i64 },
        #[route("/debts")]
        DebtsPage {},
        #[route("/debts/:id")]
        DebtDetailPage { id: i64 },
        #[route("/users")]
        Users {},
        #[route("/settings")]
        SettingsPage {},
        #[route("/audit")]
        AuditPage {},
        #[route("/reports")]
        ReportsPage {},
        #[route("/backups")]
        BackupsPage {},
        #[route("/diagnostics")]
        DiagnosticsPage {},
        #[route("/:..segments")]
        NotFound { segments: Vec<String> },
}

#[component]
fn Setup() -> Element {
    rsx! {
        views::auth::SetupForm {}
    }
}

#[component]
fn Login() -> Element {
    rsx! {
        views::auth::LoginForm {}
    }
}

#[component]
fn Forgot() -> Element {
    rsx! {
        views::auth::ForgotForm {}
    }
}

#[component]
fn ChangePassword() -> Element {
    rsx! {
        views::auth::ChangePasswordForm {}
    }
}

#[component]
fn Sell() -> Element {
    rsx! {
        views::sell::SellPage {}
    }
}

#[component]
fn Returns() -> Element {
    rsx! {
        views::returns::ReturnsPage {}
    }
}

#[component]
fn ShiftPage() -> Element {
    rsx! {
        views::shift::ShiftPage {}
    }
}

#[component]
fn Account() -> Element {
    rsx! {
        views::account::AccountPage {}
    }
}

#[component]
fn Dashboard() -> Element {
    rsx! {
        views::dashboard::DashboardPage {}
    }
}

#[component]
fn Products() -> Element {
    rsx! {
        views::products::ProductsPage {}
    }
}

#[component]
fn ProductNew() -> Element {
    rsx! {
        views::products::ProductFormPage { product_id: None }
    }
}

#[component]
fn ProductEdit(id: i64) -> Element {
    rsx! {
        views::products::ProductFormPage { key: "{id}", product_id: Some(id) }
    }
}

#[component]
fn Categories() -> Element {
    rsx! {
        views::categories::CategoriesPage {}
    }
}

#[component]
fn Inventory() -> Element {
    rsx! {
        views::inventory::InventoryPage {}
    }
}

#[component]
fn StockAuthorizationPage() -> Element {
    rsx! {
        views::stock_authorization::StockAuthorizationPage {}
    }
}

#[component]
fn TreasuryPage() -> Element {
    rsx! { views::treasury::TreasuryPage {} }
}

#[component]
fn Sales() -> Element {
    rsx! {
        views::sales::SalesPage {}
    }
}

#[component]
fn SaleDetailPage(id: i64) -> Element {
    rsx! {
        views::sales::SaleDetailPage { key: "{id}", sale_id: id }
    }
}

#[component]
fn CustomersPage() -> Element {
    rsx! {
        views::customers::CustomersPage {}
    }
}

#[component]
fn CustomerDetailPage(id: i64) -> Element {
    rsx! {
        views::customers::CustomerDetailPage { key: "{id}", customer_id: id }
    }
}

#[component]
fn DebtsPage() -> Element {
    rsx! {
        views::debts::DebtsPage {}
    }
}

#[component]
fn DebtDetailPage(id: i64) -> Element {
    rsx! {
        views::debts::DebtDetailPage { key: "{id}", debt_id: id }
    }
}

#[component]
fn Users() -> Element {
    rsx! {
        views::users::UsersPage {}
    }
}

#[component]
fn SettingsPage() -> Element {
    rsx! {
        views::settings::SettingsPage {}
    }
}

#[component]
fn AuditPage() -> Element {
    rsx! {
        views::audit::AuditPage {}
    }
}

#[component]
fn ReportsPage() -> Element {
    rsx! {
        views::reports::ReportsPage {}
    }
}

#[component]
fn BackupsPage() -> Element {
    rsx! {
        views::backups::BackupsPage {}
    }
}

#[component]
fn DiagnosticsPage() -> Element {
    rsx! {
        views::diagnostics::DiagnosticsPage {}
    }
}

#[component]
fn NotFound(segments: Vec<String>) -> Element {
    let _ = segments;
    rsx! {
        views::shell::NotFoundPage {}
    }
}
