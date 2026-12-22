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

/// Whether to link `url`. One link Codex rejects would blank the whole footer
/// and a failed check can supply its own, so take only plain https names: no
/// ports, IP addresses or international domains.
fn web_link(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let label = |l: &str| {
        !l.is_empty()
            && !l.to_ascii_lowercase().starts_with("xn--")
            && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    // URL parsers read a last label that starts with a digit as an IP address
    let named = |l: &str| l.starts_with(|c: char| c.is_ascii_alphabetic());
    url.len() <= 8192
        && host.split('.').all(label)
        && host.rsplit('.').next().is_some_and(named)
        && !url
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || crate::input::is_invisible_format(c))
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
            "http://example.org/",
            "https://",
            "https:///path",
            "https://host:8080/",
            "https://user@host/",
            "https://[::1]/",
            "https://127.0.0.1/",
            "https://example.0xff/",
            "https://a..b/",
            "https://xn--.com/",
            "https://bad host/",
            "https://bad\\host/",
            "https://example.org/\u{202e}check",
            &format!("https://a/{}", "x".repeat(8192)),
        ] {
            let out = styled(&Field::plain("x").linked(url));
            assert_eq!(out["children"], json!(["x"]), "{url}");
        }
        for url in [
            "https://github.com/o/r/pull/7",
            "https://ci.my-host.example?a=1#L3",
        ] {
            assert!(web_link(url), "{url}");
        }
    }
}
