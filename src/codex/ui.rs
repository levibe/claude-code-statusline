//! Convert the shared renderer's styled fields into Codex UI elements.

use serde_json::{Value, json};

use super::TEXT_LIMIT;

/// Wrap between indicators, keeping the two spaces between them on wide
/// terminals. Omit oversized fields before they can invalidate the footer.
pub(super) fn tree(lines: &[Vec<String>; 2]) -> Value {
    let mut budget = TEXT_LIMIT;
    let mut rows = Vec::new();
    for row in lines {
        let mut fields = Vec::new();
        for field in row {
            // The link destination is a prop with its own limit, not leaf text.
            let bytes = field
                .strip_prefix("\x1b]8;;")
                .and_then(|s| s.split_once('\x07'))
                .map_or(field.len(), |(_, label)| label.len());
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

fn styled(ansi: &str) -> Value {
    let mut children: Vec<Value> = Vec::new();
    let mut link_children: Vec<Value> = Vec::new();
    let mut link: Option<String> = None;
    let mut style = Style::default();
    let mut rest = ansi;

    let close_link = |link: &Option<String>, runs: &mut Vec<Value>, out: &mut Vec<Value>| {
        if runs.is_empty() {
            return;
        }
        match link {
            Some(href) => out.push(json!({
                "type": "link", "props": { "href": href }, "children": std::mem::take(runs),
            })),
            None => out.append(runs),
        }
    };

    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("\x1b[") {
            let end = after.find('m').unwrap_or(after.len());
            style.apply(&after[..end]);
            rest = after.get(end + 1..).unwrap_or_default();
        } else if let Some(after) = rest.strip_prefix("\x1b]8;;") {
            let end = after.find('\x07').unwrap_or(after.len());
            close_link(&link, &mut link_children, &mut children);
            // Codex refuses the whole tree over a bad link, so only web links
            link = Some(&after[..end])
                .filter(|u| web_link(u))
                .map(str::to_owned);
            rest = after.get(end + 1..).unwrap_or_default();
        } else {
            // Past the first character, which may be a lone escape
            let first = rest.chars().next().map_or(1, char::len_utf8);
            let end = rest[first..].find('\x1b').map_or(rest.len(), |i| i + first);
            let text: String = rest[..end].chars().filter(|c| !c.is_control()).collect();
            if !text.is_empty() {
                link_children.push(match style.color() {
                    Some(color) => {
                        json!({ "type": "text", "props": { "color": color }, "children": [text] })
                    }
                    None => Value::String(text),
                });
            }
            rest = &rest[end..];
        }
    }
    close_link(&link, &mut link_children, &mut children);
    json!({ "type": "text", "props": { "preserveWhitespace": true }, "children": children })
}

/// The SGR state the renderer uses: a 24-bit foreground, possibly faint.
#[derive(Default)]
struct Style {
    rgb: Option<(u8, u8, u8)>,
    faint: bool,
}

impl Style {
    fn apply(&mut self, params: &str) {
        let mut params = params.split(';');
        while let Some(p) = params.next() {
            match p {
                "" | "0" => *self = Style::default(),
                "2" => self.faint = true,
                "22" => self.faint = false,
                "39" => self.rgb = None,
                "38" => match params.next() {
                    Some("2") => {
                        let mut channel = || params.next().and_then(|c| c.parse().ok());
                        self.rgb = match (channel(), channel(), channel()) {
                            (Some(r), Some(g), Some(b)) => Some((r, g, b)),
                            _ => None,
                        };
                    }
                    // Palette colors don't arise with truecolor on
                    _ => {
                        params.next();
                        self.rgb = None;
                    }
                },
                _ => {}
            }
        }
    }

    fn color(&self) -> Option<String> {
        let (r, g, b) = self.rgb?;
        // Follow the terminal theme for neutral text. Preserve the shared
        // renderer's warning colors and distinct worktree and branch hues.
        if r == g && g == b {
            return Some(
                if self.faint || r < 200 {
                    "status-metadata"
                } else {
                    "primary"
                }
                .to_owned(),
            );
        }
        Some(format!("#{r:02x}{g:02x}{b:02x}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styled_fields_wrap_without_blank_rows() {
        let rows = [
            vec!["\x1b[38;2;135;215;215m⌥ main\x1b[0m".into(), "\x1b[38;2;95;215;135m+3\x1b[0m".into()],
            vec!["\x1b]8;;https://github.com/o/r/pull/7\x07\x1b[38;2;255;215;0m#7 draft\x1b[0m\x1b]8;;\x07".into(),
                 "\x1b[2;38;2;178;178;178m2h 5m\x1b[0m".into()],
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
        let out = tree(&[vec!["x".repeat(16385), "ok".into()], vec![]]);
        assert_eq!(out["children"][0]["children"][0]["children"], json!(["ok"]));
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
            let out = styled(&format!("\x1b]8;;{url}\x07x\x1b]8;;\x07"));
            assert_eq!(out["children"], json!(["x"]), "{url}");
        }
        assert!(web_link("https://example.org:8080/path?test=1#L3"));
        assert!(web_link("https://127.0.0.1:8080/"));
        assert!(web_link("http://[::1]:8080/"));
    }
}
