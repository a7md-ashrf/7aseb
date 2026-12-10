/// Normalize text for search while preserving the original display value.
///
/// - lowercases Latin text
/// - removes Arabic tashkeel and tatweel
/// - unifies alef variants
/// - normalizes alef maqsura and ta marbuta
/// - collapses whitespace
pub fn normalize_search(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut last_space = true;
    for ch in input.chars() {
        let ch = match ch {
            '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{0640}' => continue,
            'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
            'ى' => 'ي',
            'ة' => 'ه',
            'ؤ' => 'و',
            'ئ' => 'ي',
            _ => ch,
        };
        if ch.is_whitespace() {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
            continue;
        }
        for lower in ch.to_lowercase() {
            out.push(lower);
        }
        last_space = false;
    }
    out.trim().to_string()
}

/// Build the indexed search text for a product.
pub fn product_search_text(
    name: &str,
    description: &str,
    sku: &str,
    barcode: Option<&str>,
    category: Option<&str>,
) -> String {
    let mut raw = format!("{name} {description} {sku} {}", barcode.unwrap_or(""));
    if let Some(category) = category {
        raw.push(' ');
        raw.push_str(category);
    }
    normalize_search(&raw)
}

/// Escapes `%`, `_`, and the escape character for a `LIKE ... ESCAPE '\'`.
pub fn like_contains(input: &str) -> String {
    let escaped = input
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{escaped}%")
}

/// Escapes a user query for an FTS5 trigram MATCH expression.
pub fn fts_query(input: &str) -> String {
    let normalized = normalize_search(input);
    let escaped = normalized.replace('"', "\"\"");
    format!("\"{escaped}\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_arabic() {
        assert_eq!(normalize_search("أَحْمَد"), "احمد");
        assert_eq!(normalize_search("إبراهيم"), "ابراهيم");
        assert_eq!(normalize_search("مصطفى"), "مصطفي");
        assert_eq!(normalize_search("سبورةٌ"), "سبوره");
        assert_eq!(normalize_search("  Multiple   Spaces  "), "multiple spaces");
    }

    #[test]
    fn escapes_like_wildcards() {
        assert_eq!(like_contains("50%_off\\"), "%50\\%\\_off\\\\%");
    }

    #[test]
    fn builds_search_text() {
        let text = product_search_text("شاي", "علبة", "P000001", Some("123"), Some("بقالة"));
        assert!(text.contains("شاي"));
        assert!(text.contains("p000001"));
        assert!(text.contains("123"));
    }
}
