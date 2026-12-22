//! Web pages and mail drafts to open.

use freefall_lines::links::is_link;
use freefall_text::text::{is_space, strip};

use crate::words::quoted;

/// `com.apple.Notes` is an app.
const BUNDLES: [&str; 4] = ["com.", "org.", "net.", "io."];
/// Files and apps whose suffix is a top-level domain, too.
const FILES: [&str; 7] = [".app", ".md", ".zip", ".mov", ".py", ".java", ".ps"];
const LONGEST_LABEL: usize = 63;

/// The address in what follows "open". One that nobody may open counts, too.
pub fn link(said: &str) -> Option<String> {
    let quoted = quoted(said);
    if quoted.is_none() && said.contains(is_space) {
        return None;
    }
    let name = strip(quoted.unwrap_or(said));
    // A sentence ends in a full stop: "Open Amazon.com." So may a path.
    let spoken = name
        .strip_suffix('.')
        .filter(|name| quoted.is_none() && !name.contains(['/', '#', '?']));
    web_page(name)
        .or_else(|| web_page(spoken?))
        .or_else(|| is_link(name).then(|| name.to_owned()))
}

/// `example.com/a` with its scheme. Not every name with a dot: `budget.csv`
/// is for the app to find.
fn web_page(name: &str) -> Option<String> {
    let host = name.split(['/', '#', '?']).next()?;
    let (domain, port) = host.split_once(':').unwrap_or((host, ""));
    let is_port = port.bytes().all(|b| b.is_ascii_digit());
    (is_port && is_domain(domain)).then(|| format!("https://{name}"))
}

fn is_domain(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let Some((labels, last)) = name.rsplit_once('.') else {
        return false;
    };
    let is_bundle = labels.contains('.') && BUNDLES.iter().any(|start| name.starts_with(start));
    let is_file = FILES.iter().any(|end| name.ends_with(end));
    !is_bundle && !is_file && is_top_level(last) && labels.split('.').all(is_label)
}

fn is_label(label: &str) -> bool {
    let is_plain = label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    is_plain && (1..=LONGEST_LABEL).contains(&label.len()) && !label.starts_with('-') && !label.ends_with('-')
}

/// From IANA's list of the internet's root zone.
fn is_top_level(name: &str) -> bool {
    include_str!("tlds.txt").lines().any(|domain| domain == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_pages_from_names() {
        for page in [
            "example.com",
            "Example.CO.UK",
            "example.org:8443/path",
            "a-b.dev?q=1",
            "x.io#top",
            "com.uk",
            // These endings are of files, too, and people open such pages by name.
            "claude.ai",
            "notion.so",
            "docs.rs",
            "bun.sh",
            "allegro.pl",
        ] {
            assert_eq!(web_page(page), Some(format!("https://{page}")));
        }
        for name in [
            "Notes",
            "notes.md",
            "Safari.app",
            "com.apple.Safari",
            "budget.csv",
            "backup.zip",
            "video.mov",
            "script.py",
            "Main.java",
            "thesis.ps",
            "a_b.dev",
            "-a.dev",
            "a..dev",
            ".dev",
            "example.com:80a",
            "~/example.com",
            "you@example.com",
            "münchen.de",
        ] {
            assert_eq!(web_page(name), None, "{name}");
        }
        assert!(is_label(&"a".repeat(63)) && !is_label(&"a".repeat(64)));
    }

    #[test]
    fn a_full_stop_belongs_to_the_sentence_or_to_the_address() {
        for (said, address) in [
            ("Amazon.com.", Some("https://Amazon.com")),
            ("Amazon.com..", None),
            ("\"Amazon.com.\"", None),
            ("example.com/a.", Some("https://example.com/a.")),
            ("http://example.com.", Some("http://example.com.")),
            ("example.org:8443.", Some("https://example.org:8443")),
            ("Notes.", None),
        ] {
            assert_eq!(link(said).as_deref(), address, "{said}");
        }
    }

    #[test]
    fn knows_the_top_level_domains() {
        assert!(["com", "org", "io", "uk", "de", "app"].into_iter().all(is_top_level));
        assert!(!["csv", "heic", "local", "localhost", ""].into_iter().any(is_top_level));
        assert!(
            FILES.iter().all(|end| is_top_level(&end[1..])),
            "the others are no pages"
        );
    }
}
