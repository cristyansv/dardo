//! Scrub credentials from text before it is shown or logged.
//!
//! A gateway sometimes echoes the request back in an error: the key in a
//! `?key=` query, an `Authorization` header, or the raw key in a message.
//! [`redact`] replaces every key the brain knows and the common token shapes
//! with `[redacted]`, and keeps the rest so the error stays useful.

use std::collections::BTreeSet;
use std::sync::{LazyLock, RwLock};

use freefall_text::pattern::{Flags, Pattern, group};
use freefall_text::text;
use url::Url;

use crate::config::Config;

const MARK: &str = "[redacted]";
/// A shorter value is not a key and would scrub ordinary words.
const MIN_SECRET: usize = 8;
/// Every caller cuts errors to a few hundred characters; a provider's whole
/// error body is not worth reading.
const MAX_SCAN: usize = 64 * 1024;
const SECRET_SUFFIXES: [&str; 4] = ["_API_KEY", "_KEY", "_TOKEN", "_SECRET"];
/// Schemes whose token is the word after them. Any other scheme cannot be
/// told apart from its token, so nothing of its value survives.
const SCHEMES: &str = "(?:Token|ApiKey|API-Key|OAuth|Digest|Negotiate|Hawk|Mutual|HOBA|MAC|HMAC|AWS4-HMAC-SHA256\
                       |SCRAM-SHA-[0-9]+)";

/// The values to scrub, longest first: replacing a short one that starts a
/// longer one would leave the tail of the longer one visible.
static SECRETS: RwLock<Vec<String>> = RwLock::new(vec![]);

/// Scrub these values from now on.
pub fn remember(values: impl IntoIterator<Item = String>) {
    let mut known = SECRETS.write().unwrap_or_else(|e| e.into_inner());
    known.extend(values.into_iter().filter(|v| v.len() >= MIN_SECRET));
    known.sort_by_key(|v| std::cmp::Reverse(v.len()));
    known.dedup();
}

/// Every value in the environment that may be a secret: the keys the settings
/// name, variables named like one, and proxy passwords.
pub fn secrets_in(config: &Config) -> BTreeSet<String> {
    let named: BTreeSet<&str> = config.key_names().collect();
    let mut found = BTreeSet::new();
    for (name, value) in config.env.iter() {
        let upper = name.to_uppercase();
        if named.contains(name) || SECRET_SUFFIXES.iter().any(|s| upper.ends_with(s)) {
            found.insert(value.to_owned());
        } else if upper.ends_with("_PROXY") {
            let url = if value.contains("://") {
                value.to_owned()
            } else {
                format!("http://{value}")
            };
            if let Some(password) = Url::parse(&url).ok().as_ref().and_then(Url::password) {
                found.insert(password.to_owned());
                found.insert(percent_decoded(password));
            }
        }
    }
    found
}

fn percent_decoded(s: &str) -> String {
    url::form_urlencoded::parse(format!("v={}", s.replace('+', "%2B")).as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default()
}

struct Shape {
    pattern: Pattern,
    /// Keep group 1 before the mark.
    keep: bool,
    space: bool,
}

static SHAPES: LazyLock<Vec<Shape>> = LazyLock::new(|| {
    let any_case = Flags {
        ignore_case: true,
        ..Flags::default()
    };
    let labelled = |p: String| Shape {
        pattern: Pattern::new(&p, any_case),
        keep: true,
        space: false,
    };
    let bare = |p: &str| Shape {
        pattern: Pattern::plain(p),
        keep: false,
        space: false,
    };
    vec![
        // Authorization: Bearer <token>, Basic <token>
        Shape {
            space: true,
            ..labelled(r"\b(Bearer|Basic)\s+[A-Za-z0-9._~+/=\-]{6,}".into())
        },
        labelled(format!(
            r#"(authorization"?\s*[:=]\s*"?{SCHEMES}\s+)[^\s"',;&}}]{{6,}}"#
        )),
        labelled(format!(
            r#"(authorization"?\s*[:=]\s*"?)(?!\s*(?:(?:Bearer|Basic)|{SCHEMES})\b)[^\r\n"']+"#
        )),
        // A key or a signature in a query: a signed URL works until it expires.
        labelled(
            "([?&;](?:key|api[_-]?key|apikey|access[_-]?token|token|secret|sig|signature|x-amz-signature\
             |x-amz-security-token|x-amz-credential|x-goog-signature|x-goog-credential)=)[^&\\s\"'<>]+"
                .into(),
        ),
        labelled(format!(
            r#"((?:x-goog-api-key|x-api-key|api[_-]?key|access[_-]?token|authorization)"?\s*[:=]\s*"?)(?!Bearer\b|Basic\b|{SCHEMES}\b)[^\s"',;&}}]{{6,}}"#
        )),
        // The signature of a signed header, and cloud connection strings.
        labelled(
            r#"(\b(?:signature|accountkey|sharedaccesskey|sharedaccesssignature)"?\s*=\s*"?)[^\s"',;&}]{6,}"#.into(),
        ),
        bare(r"\bsk-[A-Za-z0-9_\-]{8,}"),
        bare(r"\bxox[abposr]-[A-Za-z0-9\-]{8,}"),
        bare(r"\bvck_[A-Za-z0-9_\-]{16,}"),
        bare(r"\bAIza[0-9A-Za-z_\-]{30,}"),
        // A JSON web token: three parts, the first one an encoded `{"alg"`.
        bare(r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{4,}\.[A-Za-z0-9_-]{4,}"),
    ]
});

/// `text` with known keys, credentials in URLs and token shapes scrubbed.
pub fn redact(text: &str) -> String {
    let mut out = text::prefix(text, MAX_SCAN).to_owned();
    for value in SECRETS.read().unwrap_or_else(|e| e.into_inner()).iter() {
        if out.contains(value.as_str()) {
            out = out.replace(value.as_str(), MARK);
        }
    }
    if out.contains("://") {
        out = scrub_url_credentials(&out);
    }
    for shape in SHAPES.iter() {
        out = shape.pattern.replace(&out, |c| match (shape.keep, shape.space) {
            (true, true) => format!("{} {MARK}", group(c, 1)),
            (true, false) => format!("{}{MARK}", group(c, 1)),
            _ => MARK.into(),
        });
    }
    out
}

/// `user:password@` in a URL. The password may hold "/" or "@", so it runs
/// from the first `://` to the last "@" of the word; the host stays readable.
fn scrub_url_credentials(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split_inclusive(text::is_space) {
        match (word.find("://"), word.rfind('@')) {
            (Some(scheme), Some(at)) if at >= scheme + 3 => {
                out.push_str(&word[..scheme + 3]);
                out.push_str(MARK);
                out.push_str(&word[at..]);
            }
            _ => out.push_str(word),
        }
    }
    out
}

/// A run of characters a key is made of, or one with a `****` mask in it.
/// "+", "/" and "=" belong to it, so a base64 secret is scrubbed whole.
static KEYISH: LazyLock<Pattern> =
    LazyLock::new(|| Pattern::plain(r"(?<![A-Za-z0-9_\-*+/=])[A-Za-z0-9_\-*+/=]{12,}(?![A-Za-z0-9_\-*+/=])"));
/// Request ids a user quotes to a provider's support.
static SUPPORT_ID: LazyLock<Pattern> = LazyLock::new(|| {
    Pattern::new(
        r"(?:req_|gen-)[A-Za-z0-9]",
        Flags {
            ignore_case: true,
            ..Flags::default()
        },
    )
});
static ID_LABEL: LazyLock<Pattern> = LazyLock::new(|| {
    Pattern::new(
        r#"\b(?:request[\s_-]?id|cf[\s_-]?ray|trace[\s_-]?id|trace|correlation[\s_-]?id)["']?\s*(?:[:=]|is)?\s*["'`(]?\s*$"#,
        Flags {
            ignore_case: true,
            ..Flags::default()
        },
    )
});

/// [`redact`] for text a provider wrote about a failed call: also scrubs
/// tokens of no known shape that look random. Words, paths, hosts, model ids
/// and request ids stay.
pub fn redact_provider_text(text: &str) -> String {
    let text = redact(text);
    KEYISH.replace(&text, |c| {
        let run = c.get(0).expect("group 0 always matches");
        let before = &text[..run.start()];
        let near = before.char_indices().rev().nth(39).map_or(0, |(i, _)| i);
        if is_keyish(run.as_str(), &before[near..]) {
            MARK.into()
        } else {
            run.as_str().into()
        }
    })
}

fn is_keyish(run: &str, before: &str) -> bool {
    if SUPPORT_ID.at_start(run).is_some() || ID_LABEL.is_in(before) {
        return false;
    }
    let masked = run.contains("****") && run.chars().any(|c| c.is_ascii_alphanumeric());
    masked
        || run.split(['-', '_', '*', '+', '/', '=']).any(looks_random)
        || (run.contains(['+', '/', '=']) && looks_base64(run))
}

/// Long, letters and digits mixed, many different characters: what words,
/// numbers, dates, UUID groups and parts of model ids never are.
fn looks_random(piece: &str) -> bool {
    let digits = piece.chars().filter(char::is_ascii_digit).count();
    let letters = piece.chars().filter(char::is_ascii_alphabetic).count();
    piece.len() >= 16 && digits >= 2 && letters >= 2 && piece.chars().collect::<BTreeSet<_>>().len() >= 10
}

/// Random base64 changes between lower case, upper case and digits about
/// every other character; a path of words does not.
fn looks_base64(run: &str) -> bool {
    let compact: Vec<char> = run.chars().filter(char::is_ascii_alphanumeric).collect();
    if compact.len() < 20 || !looks_random(&compact.iter().collect::<String>()) {
        return false;
    }
    let kind = |c: &char| (c.is_ascii_digit(), c.is_ascii_uppercase());
    let switches = compact.windows(2).filter(|w| kind(&w[0]) != kind(&w[1])).count();
    switches as f64 >= 0.3 * compact.len() as f64
}

static URL: LazyLock<Pattern> = LazyLock::new(|| Pattern::plain(r#"\b[A-Za-z][A-Za-z0-9+.\-]*://[^\s'"<>]+"#));

/// One line that is safe to show and log: scrubbed first, so a key is never
/// left half visible at the limit, and every URL cut to its scheme and host,
/// so a path or query that carries a key never shows.
pub fn error_line(text: &str, limit: usize) -> String {
    let short = URL.replace(&redact(text), |c| url_origin(group(c, 0)));
    text::prefix(&text::squash(&short), limit).to_owned()
}

fn url_origin(whole: &str) -> String {
    let end = url_end(whole);
    let (url, tail) = whole.split_at(end);
    let tail = if tail.contains("://") {
        URL.replace(tail, |c| url_origin(group(c, 0)))
    } else {
        tail.to_owned()
    };
    let origin = Url::parse(url).ok().and_then(|u| {
        let host = u.host_str().filter(|h| !h.is_empty())?;
        let port = u.port().map(|p| format!(":{p}")).unwrap_or_default();
        let more = !u.path().trim_matches('/').is_empty() || u.query().is_some() || u.fragment().is_some();
        Some(format!("{}://{host}{port}{}", u.scheme(), if more { "/…" } else { "" }))
    });
    origin.unwrap_or_else(|| "[url]".into()) + &tail
}

/// Where a URL inside a sentence ends: at a ")" that closes a parenthesis
/// opened before it, at a "(" it never closes or that follows the host, and
/// before the sentence's own punctuation.
fn url_end(url: &str) -> usize {
    let host = url.find("://").map_or(0, |i| i + 3);
    let host_end = url[host..].find(['/', '?', '#']).map_or(url.len(), |i| host + i);
    let mut end = url[host..host_end].find(['(', ')']).map_or(url.len(), |i| host + i);
    let mut open = vec![];
    for (i, c) in url[..end].char_indices() {
        match c {
            '(' => open.push(i),
            ')' if open.pop().is_none() => {
                end = i;
                break;
            }
            _ => {}
        }
    }
    if let Some(&first) = open.first() {
        end = end.min(first);
    }
    url[..end].trim_end_matches(['.', ',', ';', ':', '!', '?']).len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrubs_every_token_shape() {
        for (text, clean) in [
            (
                "Authorization: Bearer abc.def-123456",
                "Authorization: Bearer [redacted]",
            ),
            ("authorization: Token abcdef123456", "authorization: Token [redacted]"),
            ("authorization: Custom-Scheme abcdef", "authorization: [redacted]"),
            ("GET /x?key=abc123&b=1", "GET /x?key=[redacted]&b=1"),
            ("x-api-key: abcdef123", "x-api-key: [redacted]"),
            ("AccountKey=abc/def+123==;x", "AccountKey=[redacted];x"),
            ("bad key sk-ant-REDACTED", "bad key [redacted]"),
            ("xoxb-12345678-abc", "[redacted]"),
            (concat!("eyJ", "hbGciOiJub25lIn0.eyJzdWIiOiJ0In0.c2ln"), "[redacted]"),
            ("https://user:p@ss/w@host:1/x", "https://[redacted]@host:1/x"),
            (
                "HTTP 404 from api.example.com: no such model",
                "HTTP 404 from api.example.com: no such model",
            ),
        ] {
            assert_eq!(redact(text), clean, "{text}");
        }
    }

    #[test]
    fn scrubs_the_keys_it_was_told_longest_first() {
        remember(["zq-secret-1".into(), "zq-secret-1-and-more".into(), "short".into()]);
        assert_eq!(
            redact("a zq-secret-1-and-more b zq-secret-1 short"),
            "a [redacted] b [redacted] short"
        );
    }

    #[test]
    fn finds_the_secrets_in_the_environment() {
        let env = [
            ("OPENAI_API_KEY", "openai-value"),
            ("MY_SERVICE_TOKEN", "token-value"),
            ("HTTPS_PROXY", "http://me:p%40ssword@proxy:1"),
            ("EDITOR", "vim-is-not-secret"),
        ];
        let config = Config {
            env: env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            ..Config::default()
        };
        let found = secrets_in(&config);
        assert!(
            ["openai-value", "token-value", "p%40ssword", "p@ssword"]
                .iter()
                .all(|s| found.contains(*s))
        );
        assert_eq!(found.len(), 4);
    }

    #[test]
    fn scrubs_unknown_random_tokens_but_keeps_what_support_needs() {
        let masked = redact_provider_text("Incorrect key abQ1****************wxyz");
        assert_eq!(masked, "Incorrect key [redacted]");
        assert_eq!(
            redact_provider_text("key a8F3kd92LmQ0xZ71pT was refused"),
            "key [redacted] was refused"
        );
        for kept in [
            "request id req_a8F3kd92LmQ0xZ71pT",
            "trace id: a8f3kd92lmq0xz71pt00aabbccddeeff",
            "model anthropic/claude-haiku-5.5-20261001 not found",
            "at /v1beta/models/gemini-3.1-flash-lite/streamGenerateContent",
            "id 123e4567-e89b-12d3-a456-426614174000",
        ] {
            assert_eq!(redact_provider_text(kept), kept);
        }
    }

    #[test]
    fn cuts_urls_to_their_host() {
        for (text, clean) in [
            ("see https://h.example:8443/v1/x?a=b.", "see https://h.example:8443/…."),
            ("(see https://h.example/x)", "(see https://h.example/…)"),
            ("https://h.example(retry 2)", "https://h.example(retry 2)"),
            ("at https://h.example/", "at https://h.example"),
            ("two\n lines", "two lines"),
        ] {
            assert_eq!(error_line(text, 300), clean, "{text}");
        }
        assert_eq!(error_line("abcdef", 3), "abc");
    }
}
