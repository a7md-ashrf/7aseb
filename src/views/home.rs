use dioxus::prelude::*;
use crate::components::{Hero, Echo, Sidebar};

/// The Home page component that will be rendered when the current route is `[Route::Home]`
#[component]
pub fn Home() -> Element {
    rsx! {
        div { class: "h-5",
            Sidebar {}
            Hero {}
            Echo {}
        }
    }
}
