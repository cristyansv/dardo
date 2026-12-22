//! Where a service is, and whether that is this computer.

use std::net::{IpAddr, Ipv6Addr};

use url::Url;

use super::{Config, ConfigError};

pub(super) const BASE_URLS: &[(&str, &str)] = &[
    ("openai", "https://api.openai.com/v1"),
    ("anthropic", "https://api.anthropic.com/v1"),
    ("gemini", "https://generativelanguage.googleapis.com/v1beta"),
    ("openrouter", "https://openrouter.ai/api/v1"),
    ("deepseek", "https://api.deepseek.com"),
    ("vercel", "https://ai-gateway.vercel.sh/v1"),
    ("ollama", "http://localhost:11434/v1"),
    ("lmstudio", "http://localhost:1234/v1"),
    ("vllm", "http://localhost:8000/v1"),
    ("openai-compatible", "http://localhost:8000/v1"),
    ("whisper-local", "http://127.0.0.1:8178/v1"),
];

impl Config {
    /// The vendor's address, checked: keys and screenshots go there.
    pub fn base_url(&self, vendor: &str) -> Result<String, ConfigError> {
        let url = self.base_url_unchecked(vendor);
        if !url.is_empty() {
            check_base_url(
                vendor,
                &url,
                self.env.get("FREEFALL_ALLOW_CLEARTEXT_BASE_URL") == Some("1"),
            )?;
        }
        Ok(url)
    }

    /// The configured address, for a caller with a stricter check of its own.
    pub fn base_url_unchecked(&self, vendor: &str) -> String {
        let name = format!("FREEFALL_{}_BASE_URL", vendor.to_uppercase().replace('-', "_"));
        let url = self
            .env
            .get(&name)
            .or(self.base_urls.get(vendor).map(String::as_str))
            .unwrap_or("");
        url.trim_end_matches('/').to_owned()
    }
}

/// A name or address of this computer. Any other name may resolve elsewhere.
pub fn is_loopback(host: &str) -> bool {
    let name = host.trim_matches(['[', ']']).to_lowercase();
    let name = name.trim_end_matches('.');
    if name == "localhost" {
        return true;
    }
    match name.parse::<IpAddr>() {
        Ok(IpAddr::V6(ip)) => ip == Ipv6Addr::LOCALHOST || ip.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback()),
        Ok(ip) => ip.is_loopback(),
        Err(_) => false,
    }
}

/// Whether a URL points at this computer.
pub fn is_loopback_url(url: &str) -> bool {
    Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(is_loopback))
        .unwrap_or(false)
}

/// The error never repeats the URL, which may hold a credential.
fn check_base_url(vendor: &str, url: &str, cleartext_ok: bool) -> Result<(), ConfigError> {
    let bad = |why: String| Err(ConfigError(format!("base URL for {vendor:?} {why}")));
    let Ok(parsed) = Url::parse(url) else {
        return bad("is not a valid URL".into());
    };
    if !parsed.username().is_empty() || parsed.password().is_some() || parsed.authority().contains('@') {
        return bad("must not contain credentials".into());
    }
    let Some(host) = parsed
        .host_str()
        .filter(|h| !h.is_empty() && matches!(parsed.scheme(), "http" | "https"))
    else {
        return bad("must be an http:// or https:// URL".into());
    };
    if parsed.scheme() == "http" && !is_loopback(host) && !cleartext_ok {
        return bad(format!(
            "uses cleartext http:// to {host:?}, which would send keys and screenshots unencrypted; use https://, an \
             SSH tunnel to a local port, or set FREEFALL_ALLOW_CLEARTEXT_BASE_URL=1"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_names() {
        for host in [
            "localhost",
            "LOCALHOST.",
            "127.0.0.1",
            "127.9.9.9",
            "[::1]",
            "::ffff:127.0.0.1",
        ] {
            assert!(is_loopback(host), "{host}");
        }
        for host in [
            "",
            "example.com",
            "localhost.example.com",
            "10.0.0.1",
            "::ffff:10.0.0.1",
            "0.0.0.0",
        ] {
            assert!(!is_loopback(host), "{host}");
        }
    }

    #[test]
    fn a_base_url_must_not_leak() {
        let with = |url: &str| {
            let base_urls = [("openai".to_owned(), url.to_owned())].into();
            let config = Config {
                base_urls,
                ..Config::default()
            };
            config.base_url("openai")
        };
        assert_eq!(with("https://proxy.example/v1/").unwrap(), "https://proxy.example/v1");
        assert!(with("http://127.0.0.1:9/v1").is_ok());
        for (url, why) in [
            ("http://proxy.example/v1", "cleartext"),
            ("https://user:pw-1234@proxy.example/v1", "credentials"),
            ("ftp://proxy.example", "http://"),
            ("not a url", "valid URL"),
        ] {
            let e = with(url).unwrap_err().to_string();
            assert!(e.contains(why) && !e.contains("pw-1234"), "{url}: {e}");
        }
    }
}
