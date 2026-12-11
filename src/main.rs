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

const APP_ICON: Asset = asset!("/assets/7-logo.png");
const THEME_CSS: Asset = asset!("/assets/styling/theme.css");
const MAIN_CSS: Asset = asset!("/assets/styling/main.css");
const RECEIPT_CSS: Asset = asset!("/assets/styling/receipt.css");

fn load_window_icon() -> Option<dioxus::desktop::tao::window::Icon> {
    let image = image::load_from_memory(include_bytes!("../assets/7-logo.png"))
        .ok()?
        .into_rgba8();
    let (width, height) = image.dimensions();
    dioxus::desktop::tao::window::Icon::from_rgba(image.into_raw(), width, height).ok()
}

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
            std::process::exit(1);
        }
    }
}

fn launch_desktop() {
    use dioxus::desktop::{Config, LogicalSize, WindowBuilder};

    let icon = load_window_icon();
    let window = WindowBuilder::new()
        .with_title("حاسب — 7aseb")
        .with_window_icon(icon.clone())
        .with_inner_size(LogicalSize::new(1360.0, 860.0))
        .with_min_inner_size(LogicalSize::new(1024.0, 700.0));
    let mut config = Config::new().with_window(window);
    if let Some(icon) = icon {
        config = config.with_icon(icon);
    }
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
        document::Link { rel: "icon", r#type: "image/png", href: APP_ICON }
        document::Stylesheet { href: THEME_CSS }
        document::Stylesheet { href: MAIN_CSS }
        document::Stylesheet { href: RECEIPT_CSS }
        div {
            class: "app-root",
            dir: "{dir}",
            lang: lang.code(),
            onpointerdown: move |_| state.touch(),
            onkeydown: move |_| state.touch(),
            views::shell::RestartGate { Router::<Route> {} }
            components::ui::ToastHost {}
            components::ui::PosWatermark {}
        }
    }
}
