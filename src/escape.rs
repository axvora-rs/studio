//! HTML escaping matching Python `html.escape(..., quote=True)`.

/// Escape `&`, `<`, `>`, and `"` for HTML text and attribute values.
pub fn e(value: impl AsRef<str>) -> String {
    let s = value.as_ref();
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            other => out.push(other),
        }
    }
    out
}

/// Escape an optional value; `None` becomes empty.
pub fn e_opt(value: Option<&str>) -> String {
    e(value.unwrap_or(""))
}

pub fn pre(text: &str) -> String {
    format!("<pre><code>{}</code></pre>", e(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_tags_quotes_and_ampersands() {
        assert_eq!(
            e(r#"<script>"x" & y</script>"#),
            "&lt;script&gt;&quot;x&quot; &amp; y&lt;/script&gt;"
        );
    }

    #[test]
    fn escape_none_is_empty() {
        assert_eq!(e_opt(None), "");
    }
}
