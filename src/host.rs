//! This machine's name, to tell sessions on different machines apart.

use std::env;
use std::fs;

use crate::input::printable;

/// The name set in CLAUDE_STATUSLINE_HOST, else the name people know the
/// machine by (macOS's computer name, Linux's pretty hostname), else the
/// hostname up to its first dot. Each comes from a file or the kernel, so no
/// program runs.
pub fn name() -> Option<String> {
    // Lossy, as jq reads a stray non-UTF-8 byte in statusline.sh
    env::var_os("CLAUDE_STATUSLINE_HOST")
        .and_then(|name| printable(&name.to_string_lossy()))
        .or_else(pretty)
        .or_else(hostname)
}

/// The computer name from System Settings, as `scutil --get ComputerName`
/// (which statusline.sh runs) reads it.
#[cfg(target_os = "macos")]
fn pretty() -> Option<String> {
    let plist =
        fs::read_to_string("/Library/Preferences/SystemConfiguration/preferences.plist").ok()?;
    computer_name(&plist)
}

/// The pretty hostname that `hostnamectl set-hostname --pretty` writes.
#[cfg(not(target_os = "macos"))]
fn pretty() -> Option<String> {
    pretty_hostname(&fs::read_to_string("/etc/machine-info").ok()?)
}

fn hostname() -> Option<String> {
    let mut buf = [0u8; 256];
    // SAFETY: gethostname writes at most buf.len() bytes into buf
    if unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) } != 0 {
        return None;
    }
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    printable(String::from_utf8_lossy(&buf[..end]).split('.').next()?)
}

/// ComputerName's string in the XML preferences plist. The key appears once,
/// in the System dictionary.
#[cfg(any(target_os = "macos", test))]
fn computer_name(plist: &str) -> Option<String> {
    let rest = &plist[plist.find("<key>ComputerName</key>")? + 23..];
    let rest = rest.trim_start().strip_prefix("<string>")?;
    printable(&unescape_xml(&rest[..rest.find("</string>")?]))
}

#[cfg(any(target_os = "macos", test))]
fn unescape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let decoded = rest.find(';').and_then(|semi| {
            let c = match &rest[1..semi] {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                entity => {
                    let code = match entity.strip_prefix("#x") {
                        Some(hex) => u32::from_str_radix(hex, 16),
                        None => entity.strip_prefix('#')?.parse(),
                    };
                    char::from_u32(code.ok()?)?
                }
            };
            Some((c, semi + 1))
        });
        match decoded {
            Some((c, len)) => {
                out.push(c);
                rest = &rest[len..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// PRETTY_HOSTNAME from /etc/machine-info, a shell-style KEY=value file: the
/// last assignment wins (indented or not), single quotes are literal, and elsewhere a backslash
/// keeps the next character (a trailing one stays, as statusline.sh's sed
/// leaves it).
#[cfg(any(not(target_os = "macos"), test))]
fn pretty_hostname(info: &str) -> Option<String> {
    let value = info
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix("PRETTY_HOSTNAME="))
        .next_back()?;
    if let Some(quoted) = value.strip_prefix('\'') {
        return printable(quoted.strip_suffix('\'')?);
    }
    let value = match value.strip_prefix('"') {
        Some(quoted) => quoted.strip_suffix('"')?,
        None => value,
    };
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        out.push(if c == '\\' {
            chars.next().unwrap_or(c)
        } else {
            c
        });
    }
    printable(&out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plist(name: &str) -> String {
        format!(
            "<plist><dict><key>System</key><dict><key>System</key><dict>\n\
             \t<key>ComputerName</key>\n\t<string>{name}</string>\n\
             \t<key>ComputerNameEncoding</key>\n\t<integer>0</integer>\n\
             </dict></dict></dict></plist>"
        )
    }

    #[test]
    fn computer_name_keeps_spaces() {
        assert_eq!(
            computer_name(&plist("Studio A")).as_deref(),
            Some("Studio A")
        );
    }

    #[test]
    fn computer_name_decodes_entities() {
        assert_eq!(
            computer_name(&plist("Levi&apos;s Mac &amp; &#x2603;&#33; &bogus; &")).as_deref(),
            Some("Levi's Mac & ☃! &bogus; &")
        );
    }

    #[test]
    fn computer_name_missing_or_blank() {
        assert_eq!(computer_name("<plist><dict/></plist>"), None);
        assert_eq!(computer_name(&plist("")), None);
        assert_eq!(computer_name(&plist("  ")), None);
        assert_eq!(computer_name("<key>ComputerName</key><string/>"), None);
    }

    #[test]
    fn computer_name_drops_control_characters() {
        assert_eq!(
            computer_name(&plist("a\u{1b}[2Jb")).as_deref(),
            Some("a[2Jb")
        );
    }

    #[test]
    fn pretty_hostname_forms() {
        assert_eq!(
            pretty_hostname("PRETTY_HOSTNAME=\"Lennart's \\\"Laptop\\\"\"\n").as_deref(),
            Some("Lennart's \"Laptop\"")
        );
        assert_eq!(
            pretty_hostname("PRETTY_HOSTNAME='a \\ b'").as_deref(),
            Some("a \\ b")
        );
        assert_eq!(
            pretty_hostname("PRETTY_HOSTNAME=build\\ box").as_deref(),
            Some("build box")
        );
        assert_eq!(
            pretty_hostname("PRETTY_HOSTNAME=old\nCHASSIS=laptop\n  PRETTY_HOSTNAME=new\n")
                .as_deref(),
            Some("new")
        );
    }

    #[test]
    fn pretty_hostname_missing_or_blank() {
        assert_eq!(pretty_hostname("CHASSIS=laptop\n"), None);
        assert_eq!(pretty_hostname("PRETTY_HOSTNAME=\n"), None);
        assert_eq!(pretty_hostname("PRETTY_HOSTNAME=\"\"\n"), None);
        assert_eq!(pretty_hostname("PRETTY_HOSTNAME=\"unclosed\n"), None);
    }

    #[test]
    fn hostname_has_no_domain() {
        let name = hostname().expect("the test machine has a hostname");
        assert!(!name.contains('.'), "{name}");
    }
}
