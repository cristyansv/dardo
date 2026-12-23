//! What `open` opens: an app or a folder by its name, or a link.

use std::net::Ipv6Addr;
use std::sync::LazyLock;

use freefall_protocol::NotDone;
use freefall_text::pattern::Pattern;
use freefall_text::text::{is_printable, is_space, lower, nfkc_has_url_delimiter, strip};

const REFUSED: &str = "use an HTTP or HTTPS link or a mailto draft";
const INVALID: &str = "check the address and encode spaces as %20";

static ADDRESS: LazyLock<Pattern> = LazyLock::new(|| Pattern::plain(r"[^@/:,;?&%]+@[\w.-]+"));

/// It is no name of an app or a folder.
pub fn is_link(name: &str) -> bool {
    parts(strip(name)).is_some()
}

/// Why `open` refuses it. Whether there is such an app or folder is for who opens it to say.
pub fn link_error(name: &str) -> Option<String> {
    let link = strip(name);
    let (scheme, rest) = parts(link)?;
    let is_right = match scheme.as_str() {
        "http" | "https" => is_page(rest),
        "mailto" => is_draft(rest),
        _ => return Some(NotDone::OpenSchemeRefused.saying(REFUSED)),
    };
    (!is_right || !is_plain(link)).then(|| NotDone::OpenInvalidUrl.saying(INVALID))
}

/// `https`, and what comes after its colon.
fn parts(link: &str) -> Option<(String, &str)> {
    let (scheme, rest) = link.split_once(':')?;
    let is_scheme = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-');
    let begins = scheme.starts_with(|c: char| c.is_ascii_alphabetic());
    (begins && scheme.chars().all(is_scheme)).then(|| (scheme.to_ascii_lowercase(), rest))
}

/// Nothing in it ends a link early or hides in it.
fn is_plain(link: &str) -> bool {
    let breaks = |c| is_space(c) || matches!(c, '\\' | '"' | '<' | '>');
    !link.contains(breaks) && decoded(link).is_some_and(|text| is_printable(&text))
}

/// With every `%20` as what it stands for. `None`: one stands for nothing.
fn decoded(link: &str) -> Option<String> {
    let mut parts = link.split('%');
    let mut bytes = parts.next()?.as_bytes().to_vec();
    for part in parts {
        let (code, rest) = part.split_at_checked(2)?;
        let is_code = code.bytes().all(|b| b.is_ascii_hexdigit());
        bytes.push(u8::from_str_radix(code, 16).ok().filter(|_| is_code)?);
        bytes.extend(rest.as_bytes());
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// It has a host, with a port or without. A user's name before it is refused, because it can look like the host.
fn is_page(rest: &str) -> bool {
    let Some(rest) = rest.strip_prefix("//") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let (is_host, port) = match host.strip_prefix('[').and_then(|address| address.split_once(']')) {
        Some((address, port)) => (address.parse::<Ipv6Addr>().is_ok(), port),
        None => {
            let (name, port) = host.split_at(host.find(':').unwrap_or(host.len()));
            let is_odd = |c| matches!(c, '@' | '%' | '[' | ']') || nfkc_has_url_delimiter(c);
            (!name.is_empty() && !name.contains(is_odd), port)
        }
    };
    let is_port =
        |port: &str| port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok_and(|port| port > 0);
    is_host && (port.is_empty() || port.strip_prefix(':').is_some_and(is_port))
}

/// It has one address, a subject and a text at most, and no option of a mail program.
fn is_draft(rest: &str) -> bool {
    let (address, fields) = rest.split_once('?').unwrap_or((rest, ""));
    let is_field = |field: &str| {
        let name = field.split_once('=').map(|(name, _)| lower(name));
        matches!(name.as_deref(), Some("subject" | "body"))
    };
    !rest.contains('#') && ADDRESS.is_whole(address) && (fields.is_empty() || fields.split('&').all(is_field))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_a_draft_or_a_name_opens() {
        for link in [
            "Safari",
            "/Applications",
            "https://example.org/a?b=c#d",
            "HTTP://example.org:8080",
            "https://example.org:0080/",
            "https://[::1]/",
            "https://[::ffff:1.2.3.4]:443/x",
            "https://example.org/%C3%A9",
            "mailto:a@example.org",
            "mailto:a@example.org?subject=Hi%20there&Body=x",
        ] {
            assert_eq!(link_error(link), None, "{link}");
        }
    }

    #[test]
    fn a_link_that_is_not_what_it_seems_does_not() {
        for (link, why) in [
            ("file:///etc/passwd", REFUSED),
            ("javascript:alert(1)", REFUSED),
            ("https://a b", INVALID),
            ("https://example.org/%zz", INVALID),
            ("https://example.org/%+1", INVALID),
            ("https://example.org/%4", INVALID),
            ("https://example.org/%00", INVALID),
            ("https://", INVALID),
            ("https:example.org", INVALID),
            ("https://u@example.org", INVALID),
            ("https://example.org:0", INVALID),
            ("https://example.org:65536", INVALID),
            ("https://example.org:+80", INVALID),
            ("https://example.org:", INVALID),
            ("https://[1.2.3.4]/", INVALID),
            ("https://[::1/", INVALID),
            ("https://[::1]x/", INVALID),
            ("https://x[::1]/", INVALID),
            ("https://x[1]/", INVALID),
            ("https://ex\u{ff0f}ample.org", INVALID),
            ("mailto://a@example.org", INVALID),
            ("mailto:a@example.org#x", INVALID),
            ("mailto:a@example.org?cc=b@example.org", INVALID),
            ("mailto:a@example.org?subject", INVALID),
            ("mailto:a,b@example.org", INVALID),
        ] {
            let code = if why == REFUSED {
                "open_scheme_refused"
            } else {
                "open_invalid_url"
            };
            assert_eq!(link_error(link), Some(format!("{code}: {why}")), "{link}");
        }
    }

    #[test]
    fn a_name_with_a_scheme_is_a_link() {
        assert!(is_link(" https://example.org") && is_link("file:x"));
        assert!(!is_link("Notes") && !is_link("1:2") && !is_link("a b: c"));
    }
}
