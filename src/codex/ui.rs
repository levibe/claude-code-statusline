//! Convert the shared renderer's styled fields into Codex UI elements.

use serde_json::{Value, json};

use super::TEXT_LIMIT;
use crate::render::{Fg, Field, Rows};

/// Wrap between indicators, keeping the two spaces between them on wide
/// terminals. Omit oversized fields before they can invalidate the footer.
pub(super) fn tree(lines: &Rows) -> Value {
    let mut budget = TEXT_LIMIT;
    let mut rows = Vec::new();
    for row in lines {
        let mut fields = Vec::new();
        for field in row {
            // Only visible text counts. Link targets have their own limit.
            let bytes: usize = field.spans.iter().map(|span| span.text.len()).sum();
            if bytes <= budget {
                budget -= bytes;
                fields.push(styled(field));
            }
        }
        if !fields.is_empty() {
            rows.push(json!({
                "type": "row",
                "props": { "gap": 2, "rowGap": 0, "wrap": "wrap" },
                "children": fields,
            }));
        }
    }
    if rows.is_empty() {
        return Value::Null;
    }
    json!({ "type": "col", "props": { "gap": 0 }, "children": rows })
}

/// Failed checks can supply their own URL. Keep the label even if the
/// destination isn't an absolute web URL Codex accepts.
fn web_link(url: &str) -> bool {
    if url.len() > 8192
        || url
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || crate::input::is_invisible_format(c))
    {
        return false;
    }
    let Ok(uri) = url.parse::<ureq::http::Uri>() else {
        return false;
    };
    let Some(authority) = uri.authority() else {
        return false;
    };
    let host = authority.host();
    if !matches!(uri.scheme_str(), Some("http" | "https")) || host.is_empty() {
        return false;
    }
    if authority.as_str() != host {
        let Some(port) = authority
            .as_str()
            .strip_prefix(host)
            .and_then(|s| s.strip_prefix(':'))
        else {
            return false;
        };
        if !port.bytes().all(|b| b.is_ascii_digit()) || port.parse::<u16>().is_err() {
            return false;
        }
    }
    if let Some(ip) = host.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return ip.parse::<std::net::Ipv6Addr>().is_ok();
    }
    // HTTP Uri accepts authorities that web URL parsers reject. Keep plain
    // ASCII names and require canonical IPv4 for numeric final labels.
    let host = host.strip_suffix('.').unwrap_or(host);
    let last = host.rsplit('.').next().unwrap_or_default();
    if last.bytes().all(|b| b.is_ascii_digit())
        || last
            .to_ascii_lowercase()
            .strip_prefix("0x")
            .is_some_and(|digits| digits.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return host.parse::<std::net::Ipv4Addr>().is_ok();
    }
    host.split('.').all(|label| {
        !label.is_empty()
            && !label.to_ascii_lowercase().starts_with("xn--")
            && label
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    })
}

fn styled(field: &Field) -> Value {
    let mut children = Vec::new();
    for span in &field.spans {
        let text: String = span.text.chars().filter(|c| !c.is_control()).collect();
        if text.is_empty() {
            continue;
        }
        children.push(match span.fg.and_then(color) {
            Some(color) => {
                json!({ "type": "text", "props": { "color": color }, "children": [text] })
            }
            None => Value::String(text),
        });
    }
    // An invalid destination would invalidate the entire footer.
    if let Some(href) = field.link.as_deref().filter(|url| web_link(url)) {
        children = vec![json!({ "type": "link", "props": { "href": href }, "children": children })];
    }
    json!({ "type": "text", "props": { "preserveWhitespace": true }, "children": children })
}

fn color(fg: Fg) -> Option<String> {
    let (r, g, b) = fg.to_rgb()?;
    // Use theme colors for neutral text and preserve warning and branch hues.
    if r == g && g == b {
        return Some(
            if fg.faint || r < 200 {
                "status-metadata"
            } else {
                "primary"
            }
            .to_owned(),
        );
    }
    Some(format!("#{r:02x}{g:02x}{b:02x}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styled_fields_wrap_without_blank_rows() {
        let rows = [
            vec![
                Field::colored(Fg::new(116), "⌥ main"),
                Field::colored(Fg::new(78), "+3"),
            ],
            vec![
                Field::colored(Fg::new(220), "#7 draft").linked("https://github.com/o/r/pull/7"),
                Field::colored(Fg::faint(249, (194, 194, 194)), "2h 5m"),
            ],
        ];
        let out = tree(&rows);
        assert_eq!(out["type"], "col");
        let first = &out["children"][0];
        assert_eq!(first["type"], "row");
        assert_eq!(first["props"], json!({"gap":2, "rowGap":0, "wrap":"wrap"}));
        assert_eq!(
            first["children"][0]["children"][0]["props"]["color"],
            "#87d7d7"
        );
        assert_eq!(
            first["children"][1]["children"][0]["props"]["color"],
            "#5fd787"
        );
        let second = &out["children"][1]["children"];
        assert_eq!(
            second[0]["children"][0]["props"]["href"],
            "https://github.com/o/r/pull/7"
        );
        assert_eq!(
            second[1]["children"][0]["props"]["color"],
            "status-metadata"
        );
    }

    #[test]
    fn empty_lines_clear_the_footer() {
        assert_eq!(tree(&[vec![], vec![]]), Value::Null);
        let out = tree(&[
            vec![Field::plain("x".repeat(16385)), Field::plain("ok")],
            vec![],
        ]);
        assert_eq!(out["children"][0]["children"][0]["children"], json!(["ok"]));
    }

    #[test]
    fn text_cannot_inject_styles_or_links() {
        let field = Field::plain("\x1b[31mred\x1b]8;;https://example.org\x07link");
        let out = styled(&field);
        assert_eq!(
            out["children"],
            json!(["[31mred]8;;https://example.orglink"])
        );
    }

    #[test]
    fn invalid_links_keep_the_label() {
        for url in [
            "file:///etc/passwd",
            "https://",
            "https://[invalid",
            "https://host:99999",
            "https://host:+80",
            "https://[::1]extra:80",
            "https://user@host:8080",
            "https://999.999.999.999/check",
            "https://example.123./",
            "https://example.0xff/",
            "https://xn--.com/",
            "https://bad host",
            "https://example.org/\u{202e}check",
            "https://example.org/check#\u{2066}run",
            &format!("https://a/{}", "x".repeat(8192)),
        ] {
            let out = styled(&Field::plain("x").linked(url));
            assert_eq!(out["children"], json!(["x"]), "{url}");
        }
        assert!(web_link("https://example.org:8080/path?test=1#L3"));
        assert!(web_link("https://127.0.0.1:8080/"));
        assert!(web_link("http://[::1]:8080/"));
    }
}
