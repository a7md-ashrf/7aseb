use dioxus::prelude::*;

fn raw_svg(name: &str) -> &'static str {
    match name {
        "activity" => include_str!("../../assets/icons/activity.svg"),
        "alert-circle" | "circle-alert" => include_str!("../../assets/icons/alert-circle.svg"),
        "alert-triangle" | "triangle-alert" => {
            include_str!("../../assets/icons/alert-triangle.svg")
        }
        "banknote" => include_str!("../../assets/icons/banknote.svg"),
        "bar-chart-3" | "chart-bar" => include_str!("../../assets/icons/bar-chart-3.svg"),
        "boxes" => include_str!("../../assets/icons/boxes.svg"),
        "check" => include_str!("../../assets/icons/check.svg"),
        "check-circle" | "circle-check" => include_str!("../../assets/icons/check-circle.svg"),
        "clipboard-list" => include_str!("../../assets/icons/clipboard-list.svg"),
        "clock" => include_str!("../../assets/icons/clock.svg"),
        "coins" => include_str!("../../assets/icons/coins.svg"),
        "credit-card" => include_str!("../../assets/icons/credit-card.svg"),
        "database-backup" => include_str!("../../assets/icons/database-backup.svg"),
        "file-question" => include_str!("../../assets/icons/file-question.svg"),
        "inbox" => include_str!("../../assets/icons/inbox.svg"),
        "key-round" | "key" => include_str!("../../assets/icons/key-round.svg"),
        "layout-dashboard" => include_str!("../../assets/icons/layout-dashboard.svg"),
        "lock" => include_str!("../../assets/icons/lock.svg"),
        "log-out" => include_str!("../../assets/icons/log-out.svg"),
        "minus" => include_str!("../../assets/icons/minus.svg"),
        "package" => include_str!("../../assets/icons/package.svg"),
        "pause" => include_str!("../../assets/icons/pause.svg"),
        "pencil" | "edit" => include_str!("../../assets/icons/pencil.svg"),
        "plus" => include_str!("../../assets/icons/plus.svg"),
        "receipt" => include_str!("../../assets/icons/receipt.svg"),
        "rotate-ccw" | "undo" => include_str!("../../assets/icons/rotate-ccw.svg"),
        "search" => include_str!("../../assets/icons/search.svg"),
        "settings" => include_str!("../../assets/icons/settings.svg"),
        "shopping-cart" => include_str!("../../assets/icons/shopping-cart.svg"),
        "tags" => include_str!("../../assets/icons/tags.svg"),
        "trash-2" | "trash" => include_str!("../../assets/icons/trash-2.svg"),
        "trending-down" => include_str!("../../assets/icons/trending-down.svg"),
        "trending-up" => include_str!("../../assets/icons/trending-up.svg"),
        "user-cog" => include_str!("../../assets/icons/user-cog.svg"),
        "users" => include_str!("../../assets/icons/users.svg"),
        "wallet" => include_str!("../../assets/icons/wallet.svg"),
        "x" | "close" => include_str!("../../assets/icons/x.svg"),
        _ => include_str!("../../assets/icons/inbox.svg"),
    }
}

fn inner_svg(name: &str) -> &'static str {
    let svg = raw_svg(name);
    let after_open = svg.find('>').map(|index| &svg[index + 1..]).unwrap_or(svg);
    let before_close = after_open
        .rfind("</svg>")
        .map(|index| &after_open[..index])
        .unwrap_or(after_open);
    before_close.trim()
}

/// Reusable offline SVG icon component (Lucide 24x24 outline set).
///
/// Icons are loaded at compile time from `assets/icons/*.svg` via `include_str!`
/// and styled with `stroke={color}` (`currentColor` by default).
#[component]
pub fn Icon(
    name: String,
    #[props(default = 18)] size: u32,
    #[props(default = "currentColor".to_string())] color: String,
    #[props(default)] class: String,
) -> Element {
    let inner = inner_svg(&name);
    let class_attr = if class.is_empty() {
        "icon".to_string()
    } else {
        format!("icon {class}")
    };
    rsx! {
        svg {
            class: "{class_attr}",
            "data-icon": "{name}",
            xmlns: "http://www.w3.org/2000/svg",
            width: "{size}",
            height: "{size}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "{color}",
            stroke_width: "2",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            "aria-hidden": "true",
            "focusable": "false",
            dangerous_inner_html: "{inner}",
        }
    }
}
