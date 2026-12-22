//! Encode a footer for terminals, with OSC 8 links and palette or RGB colors.

use std::fmt::Write;

use crate::render::{Fg, Rows};

const RESET: &str = "\x1b[0m";

fn color(out: &mut String, fg: Fg, truecolor: bool) {
    out.push_str(if fg.faint { "\x1b[2;" } else { "\x1b[" });
    match fg.to_rgb().filter(|_| truecolor) {
        Some((r, g, b)) => write!(out, "38;2;{r};{g};{b}m"),
        None => write!(out, "38;5;{}m", fg.index),
    }
    .unwrap();
}

pub fn encode(rows: &Rows, truecolor: bool) -> String {
    let mut out = String::new();
    for row in rows.iter().filter(|row| !row.is_empty()) {
        if !out.is_empty() {
            out.push('\n');
        }
        for (i, field) in row.iter().enumerate() {
            if i > 0 {
                out.push_str("  ");
            }
            if let Some(url) = &field.link {
                write!(out, "\x1b]8;;{url}\x07").unwrap();
            }
            let mut active: Option<Fg> = None;
            for span in &field.spans {
                if let Some(prev) = active
                    && span.fg.is_none_or(|next| prev.faint && !next.faint)
                {
                    out.push_str(RESET);
                }
                if let Some(fg) = span.fg {
                    color(&mut out, fg, truecolor);
                }
                out.push_str(&span.text);
                active = span.fg;
            }
            if active.is_some() {
                out.push_str(RESET);
            }
            if field.link.is_some() {
                out.push_str("\x1b]8;;\x07");
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::Field;

    #[test]
    fn colors_links_and_empty_rows() {
        let rows = [
            vec![],
            vec![
                Field::colored(Fg::faint(249, (194, 194, 194)), "2h"),
                Field::colored(Fg::new(247), "PR").linked("https://example.org"),
            ],
        ];
        assert_eq!(
            encode(&rows, false),
            "\x1b[2;38;5;249m2h\x1b[0m  \x1b]8;;https://example.org\x07\x1b[38;5;247mPR\x1b[0m\x1b]8;;\x07"
        );
        assert_eq!(
            encode(&rows, true),
            "\x1b[2;38;2;194;194;194m2h\x1b[0m  \x1b]8;;https://example.org\x07\x1b[38;2;158;158;158mPR\x1b[0m\x1b]8;;\x07"
        );
    }
}
