//! Validation and normalization shared by the two input formats.

/// Lowercase hex, two digits a byte.
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

/// The JSON value at a path of object keys.
pub fn at<'a>(root: &'a serde_json::Value, path: &[&str]) -> Option<&'a serde_json::Value> {
    path.iter().try_fold(root, |v, key| v.get(key))
}

pub fn cost_cents(usd: Option<f64>) -> i64 {
    usd.filter(|&usd| usd > 0.0 && usd < 1e9)
        .map_or(0, |usd| (usd * 100.0 + 0.5).floor() as i64)
}

/// The folder name `dir` shows: `~` at home, otherwise the last component
/// of `path`. None for `/`, an empty path, or a name with nothing visible.
/// Trailing slashes on either side don't stop home from matching.
pub fn folder(path: &str, home: &str) -> Option<String> {
    let home = home.trim_end_matches('/');
    if !home.is_empty() && path.trim_end_matches('/') == home {
        return Some("~".to_owned());
    }
    printable(path.split('/').rfind(|c| !c.is_empty()).unwrap_or(""))
}

/// A name made safe to print: control, zero-width, and bidi characters are
/// dropped so it can't move the cursor, recolor the line, or reverse what
/// follows. None when nothing visible is left.
pub fn printable(s: &str) -> Option<String> {
    let s: String = s
        .chars()
        .filter(|&c| !c.is_control() && !is_invisible_format(c))
        .collect();
    (!s.trim().is_empty()).then_some(s)
}

/// Zero-width, bidi, and line-separator characters, which `is_control` lets
/// through. The zero-width joiner (U+200D) stays: emoji sequences need it.
/// statusline.sh drops the same set.
pub(crate) fn is_invisible_format(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{061C}'
            | '\u{180E}'
            | '\u{200B}'
            | '\u{200C}'
            | '\u{200E}'
            | '\u{200F}'
            | '\u{2028}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FEFF}'
    )
}

/// A number made only of ASCII digits, as statusline.sh's `case *[!0-9]*`
/// accepts; None for anything else, or one too large for i64.
pub fn parse_digits(s: &str) -> Option<i64> {
    is_digits(s).then(|| s.parse().ok()).flatten()
}

pub fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_names() {
        assert_eq!(folder("/work/app", "/home/me").as_deref(), Some("app"));
        assert_eq!(folder("/work/app//", "/home/me").as_deref(), Some("app"));
        assert_eq!(folder("/home/me", "/home/me").as_deref(), Some("~"));
        assert_eq!(folder("/home/me/", "/home/me").as_deref(), Some("~"));
        assert_eq!(folder("/home/me", "/home/me/").as_deref(), Some("~"));
        assert_eq!(folder("/home/me/src", "/home/me").as_deref(), Some("src"));
        assert_eq!(folder("/home/me", "").as_deref(), Some("me"));
        assert_eq!(folder("/", "/home/me"), None);
        assert_eq!(folder("", ""), None);
        assert_eq!(folder("/work/a\u{1b}[31mb", "").as_deref(), Some("a[31mb"));
        // A control character after the last slash is all that's left
        assert_eq!(folder("/work/app/\n", ""), None);
    }
}
