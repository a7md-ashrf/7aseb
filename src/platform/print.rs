/// JavaScript that opens the system print dialog for the receipt area.
/// The page rule follows the rendered receipt (58/80 mm), and two animation
/// frames give Dioxus time to mount a newly committed sale's receipt first.
pub const PRINT_JS: &str = r#"
(() => {
    requestAnimationFrame(() => requestAnimationFrame(() => {
        const receipt = document.querySelector('.receipt-print-area');
        const renderedWidth = receipt ? receipt.style.width : '';
        const width = /^\d{2,3}mm$/.test(renderedWidth) ? renderedWidth : '80mm';
        let style = document.getElementById('receipt-dynamic-page-style');
        if (!style) {
            style = document.createElement('style');
            style.id = 'receipt-dynamic-page-style';
            document.head.appendChild(style);
        }
        style.textContent = `@media print {
            @page { size: ${width} auto; margin: 0; }
            html, body { width: ${width} !important; }
            .receipt-print-area { width: ${width} !important; }
        }`;
        window.print();
    }));
})();
"#;

/// Best-effort print call. The sale is committed before this is invoked.
pub fn print() {
    let _ = dioxus::document::eval(PRINT_JS);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn print_waits_for_mount_and_uses_rendered_paper_width() {
        assert!(PRINT_JS.contains("receipt.style.width"));
        assert!(PRINT_JS.contains("@page { size: ${width} auto"));
        assert_eq!(PRINT_JS.matches("requestAnimationFrame").count(), 2);
    }
}
