#![allow(dead_code, unused, unreachable_code)]
mod app;
mod components;
mod data;
mod domain;
mod i18n;
mod platform;
mod routes;
mod services;
mod views;

use dioxus::prelude::*;

use app::AppState;
use routes::Route;

const FAVICON: Asset = asset!("/assets/favicon.ico");
const THEME_CSS: Asset = asset!("/assets/styling/theme.css");
const MAIN_CSS: Asset = asset!("/assets/styling/main.css");
const RECEIPT_CSS: Asset = asset!("/assets/styling/receipt.css");

fn main() {
    match services::init_global() {
        Ok(_) => launch_desktop(),
        Err(error) => {
            let message = format!(
                "تعذر تشغيل حاسب:\n{}\n\n{}",
                crate::i18n::t(crate::i18n::Language::Ar, &error.key),
                error.detail.unwrap_or_default()
            );
            eprintln!("{message}");
            let _ = rfd::MessageDialog::new()
                .set_title("حاسب — 7aseb")
                .set_description(&message)
                .set_level(rfd::MessageLevel::Error)
                .show();
        }
    }
}

fn launch_desktop() {
    use dioxus::desktop::{Config, LogicalSize, WindowBuilder};

    let window = WindowBuilder::new()
        .with_title("حاسب — 7aseb")
        .with_inner_size(LogicalSize::new(1360.0, 860.0))
        .with_min_inner_size(LogicalSize::new(1024.0, 700.0));
    let config = Config::new().with_window(window);
    dioxus::LaunchBuilder::desktop()
        .with_cfg(config)
        .launch(App);
}

#[component]
fn App() -> Element {
    use_context_provider(AppState::new);
    let mut state = use_context::<AppState>();
    let lang = state.lang();
    let dir = lang.direction();
    rsx! {
        document::Title { "حاسب — 7aseb" }
        document::Link { rel: "icon", href: FAVICON }
        document::Stylesheet { href: THEME_CSS }
        document::Stylesheet { href: MAIN_CSS }
        document::Stylesheet { href: RECEIPT_CSS }
        div {
            class: "app-root",
            dir: "{dir}",
            lang: lang.code(),
            onpointerdown: move |_| state.touch(),
            onkeydown: move |_| state.touch(),
            Router::<Route> {}
            components::ui::ToastHost {}
        }
    }
}
