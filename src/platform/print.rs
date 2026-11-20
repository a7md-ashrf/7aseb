/// JavaScript that opens the system print dialog for the receipt area.
pub const PRINT_JS: &str = "window.print();";

/// Best-effort print call. The sale is committed before this is invoked.
pub fn print() {
    let _ = dioxus::document::eval(PRINT_JS);
}
