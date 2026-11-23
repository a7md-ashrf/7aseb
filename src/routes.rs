// The Routable derive emits an unreachable-call artifact in its generated
// matcher; this narrow module-level allow covers only that macro output.
#![allow(unreachable_code)]

use dioxus::prelude::*;

use crate::app::AppState;
use crate::views;
use crate::views::shell::{AppLayout, AuthLayout};

/// Application routes. Auth routes use a branded split layout; everything
/// else uses the role-aware application shell.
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
        #[route("/admin")]
        Dashboard {},
        #[route("/admin/products")]
        Products {},
        #[route("/admin/products/new")]
        ProductNew {},
        #[route("/admin/products/:id")]
        ProductEdit { id: i64 },
        #[route("/admin/categories")]
        Categories {},
        #[route("/admin/inventory")]
        Inventory {},
        #[route("/admin/sales")]
        Sales {},
        #[route("/admin/sales/:id")]
        SaleDetailPage { id: i64 },
        #[route("/admin/returns")]
        AdminReturns {},
        #[route("/admin/users")]
        Users {},
        #[route("/admin/settings")]
        SettingsPage {},
        #[route("/admin/audit")]
        AuditPage {},
        #[route("/admin/reports")]
        ReportsPage {},
        #[route("/admin/backups")]
        BackupsPage {},
        #[route("/admin/diagnostics")]
        DiagnosticsPage {},
        #[route("/:..segments")]
        NotFound { segments: Vec<String> },
}

#[component]
fn Setup() -> Element {
    rsx! { views::auth::SetupForm {} }
}

#[component]
fn Login() -> Element {
    rsx! { views::auth::LoginForm {} }
}

#[component]
fn Forgot() -> Element {
    rsx! { views::auth::ForgotForm {} }
}

#[component]
fn ChangePassword() -> Element {
    rsx! { views::auth::ChangePasswordForm {} }
}

#[component]
fn Sell() -> Element {
    rsx! { views::sell::SellPage {} }
}

#[component]
fn Returns() -> Element {
    rsx! { views::returns::CashierReturnsPage {} }
}

#[component]
fn ShiftPage() -> Element {
    rsx! { views::shift::ShiftPage {} }
}

#[component]
fn Account() -> Element {
    rsx! { views::account::AccountPage {} }
}

fn admin_guard(children: Element) -> Element {
    let state = use_context::<AppState>();
    if state.is_admin() {
        children
    } else {
        rsx! { views::shell::ForbiddenPage {} }
    }
}

#[component]
fn Dashboard() -> Element {
    admin_guard(rsx! { views::dashboard::DashboardPage {} })
}

#[component]
fn Products() -> Element {
    admin_guard(rsx! { views::products::ProductsPage {} })
}

#[component]
fn ProductNew() -> Element {
    admin_guard(rsx! { views::products::ProductFormPage { product_id: None } })
}

#[component]
fn ProductEdit(id: i64) -> Element {
    admin_guard(rsx! { views::products::ProductFormPage { product_id: Some(id) } })
}

#[component]
fn Categories() -> Element {
    admin_guard(rsx! { views::categories::CategoriesPage {} })
}

#[component]
fn Inventory() -> Element {
    admin_guard(rsx! { views::inventory::InventoryPage {} })
}

#[component]
fn Sales() -> Element {
    admin_guard(rsx! { views::sales::SalesPage {} })
}

#[component]
fn SaleDetailPage(id: i64) -> Element {
    admin_guard(rsx! { views::sales::SaleDetailPage { sale_id: id } })
}

#[component]
fn AdminReturns() -> Element {
    admin_guard(rsx! { views::returns::AdminReturnsPage {} })
}

#[component]
fn Users() -> Element {
    admin_guard(rsx! { views::users::UsersPage {} })
}

#[component]
fn SettingsPage() -> Element {
    admin_guard(rsx! { views::settings::SettingsPage {} })
}

#[component]
fn AuditPage() -> Element {
    admin_guard(rsx! { views::audit::AuditPage {} })
}

#[component]
fn ReportsPage() -> Element {
    admin_guard(rsx! { views::reports::ReportsPage {} })
}

#[component]
fn BackupsPage() -> Element {
    admin_guard(rsx! { views::backups::BackupsPage {} })
}

#[component]
fn DiagnosticsPage() -> Element {
    admin_guard(rsx! { views::diagnostics::DiagnosticsPage {} })
}

#[component]
fn NotFound(segments: Vec<String>) -> Element {
    let _ = segments;
    rsx! { views::shell::NotFoundPage {} }
}
