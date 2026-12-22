//! Whether a key is good: one question to whoever gave it to the user. It
//! costs nothing and says nothing else about them.

use std::time::Duration;

use freefall_http::{Http, Problem};
use freefall_kernel::Config;

use crate::anthropic;

const LIMIT: Duration = Duration::from_secs(10);
const REFUSED: &str = "They do not take this key. Check it and paste it again.";

/// It goes where a model of the same vendor would send it. An error is their
/// no: whoever does not answer, or answers something else, says nothing about
/// the key.
pub async fn check(vendor: &str, key: &str, config: &Config, http: &Http) -> Result<(), String> {
    // An address that gets no pictures gets no key either.
    let Ok(address) = config.base_url(vendor) else {
        return Ok(());
    };
    let about_the_key = if vendor == "openrouter" { "key" } else { "models" };
    let request = http.get(&format!("{address}/{about_the_key}")).timeout(LIMIT);
    let request = match vendor {
        "anthropic" => request
            .header("x-api-key", key)
            .header("anthropic-version", anthropic::API_VERSION),
        "gemini" => request.header("x-goog-api-key", key),
        _ => request.bearer_auth(key),
    };
    let no = match http.send(request).await.map_err(|why| why.problem) {
        Err(Problem::Status { code, .. }) => matches!(code, 401 | 403) || (code == 400 && vendor == "gemini"),
        // It has characters that nobody can send.
        Err(Problem::Unusable) => true,
        _ => false,
    };
    if no { Err(REFUSED.into()) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use freefall_http::testing::{Answer, StubServer};
    use freefall_kernel::Config;

    use super::*;

    /// What they answer about a key, and what was sent to them.
    async fn checked(vendor: &str, key: &str, answer: Option<Answer>) -> (Result<(), String>, StubServer) {
        let server = StubServer::start(answer);
        let config = at(vendor, &server.url("/v1"));
        (check(vendor, key, &config, &Http::new()).await, server)
    }

    fn at(vendor: &str, url: &str) -> Config {
        let name = format!("FREEFALL_{}_BASE_URL", vendor.to_uppercase());
        Config {
            env: [(name, url.to_owned())].into_iter().collect(),
            ..Config::default()
        }
    }

    #[tokio::test]
    async fn each_is_asked_in_its_own_way() {
        for (vendor, path, header, value) in [
            ("openai", "/v1/models", "authorization", "Bearer k"),
            ("deepseek", "/v1/models", "authorization", "Bearer k"),
            ("openrouter", "/v1/key", "authorization", "Bearer k"),
            ("anthropic", "/v1/models", "x-api-key", "k"),
            ("gemini", "/v1/models", "x-goog-api-key", "k"),
        ] {
            let (said, server) = checked(vendor, "k", Some(Answer::ok("{}"))).await;
            assert_eq!(said, Ok(()));
            let request = &server.requests()[0];
            assert_eq!(
                (&*request.path, request.header(header)),
                (path, Some(value)),
                "{vendor}"
            );
        }
    }

    #[tokio::test]
    async fn only_their_no_is_an_error() {
        for (vendor, code, is_good) in [
            ("openai", 200, true),
            ("openai", 401, false),
            ("openai", 403, false),
            // They have no money left, or too many requests.
            ("openai", 402, true),
            ("openai", 429, true),
            ("openai", 500, true),
            // A gateway without a list of models.
            ("openai", 400, true),
            ("openai", 404, true),
            ("gemini", 400, false),
        ] {
            let (said, _) = checked(vendor, "k", Some(Answer::status(code, "{}"))).await;
            assert_eq!(said.is_ok(), is_good, "{vendor} {code}");
        }
        let (said, _) = checked("openai", "k", None).await;
        assert_eq!(said, Ok(()), "nobody answers");
    }

    #[tokio::test]
    async fn no_key_has_such_characters() {
        let (said, server) = checked("openai", "two\nlines", Some(Answer::ok("{}"))).await;
        assert_eq!(said, Err(REFUSED.into()));
        assert!(server.requests().is_empty());
    }

    #[tokio::test]
    async fn an_address_that_nobody_can_trust_gets_no_key() {
        let config = at("openai", "http://example.org/v1");
        assert!(config.base_url("openai").is_err());
        assert_eq!(check("openai", "k", &config, &Http::new()).await, Ok(()));
    }
}
