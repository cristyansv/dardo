//! A model behind an address: one POST per turn, the reply as events.

use std::cell::Cell;

use async_stream::try_stream;
use freefall_http::{Http, HttpError, Request};
use freefall_kernel::{ModelError, StreamTiming};
use futures_util::Stream;
use serde::Serialize;
use serde_json::Value;

pub struct Endpoint {
    http: Http,
    name: String,
    url: String,
    headers: Vec<(&'static str, String)>,
    /// What the user has to do first: the service needs a key and has none.
    no_key: Option<&'static str>,
}

impl Endpoint {
    /// `name`: the model as the settings name it, `vendor:model`.
    pub fn new(http: &Http, name: String, url: String) -> Endpoint {
        Endpoint {
            http: http.clone(),
            name,
            url,
            headers: vec![],
            no_key: None,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn header(mut self, name: &'static str, value: impl Into<String>) -> Endpoint {
        self.headers.push((name, value.into()));
        self
    }

    /// `without`: what to tell the user when there is no key, for a service
    /// that needs one. It is not asked then.
    pub fn key(mut self, header: &'static str, key: Option<String>, without: Option<&'static str>) -> Endpoint {
        match key {
            Some(key) => self.header(header, key),
            None => {
                self.no_key = without;
                self
            }
        }
    }

    pub fn events<'a, P: Serialize>(
        &'a self,
        payload: &'a P,
        timing: &'a StreamTiming,
    ) -> impl Stream<Item = Result<Value, ModelError>> + 'a {
        try_stream! {
            if let Some(why) = self.no_key {
                Err(ModelError::other(why))?;
            }
            let request = Request { url: &self.url, headers: &self.headers, payload, timeout: None };
            for await event in self.http.events(request, timing) {
                yield event.map_err(|e| self.explained(e))?;
            }
        }
    }

    /// A model the server does not have is a setting to change.
    fn explained(&self, e: HttpError) -> ModelError {
        if e.code() != Some(404) {
            return e.into();
        }
        let vendor = self.name.split(':').next().unwrap_or_default();
        let hint = format!(
            " Freefall asked this server for the model \"{}\", from the `provider` setting. Name one that the server has \
             in ~/.config/freefall/config.toml: provider = \"{vendor}:<model name>\".",
            self.name
        );
        e.with_hint(&hint).into()
    }
}

pub fn bearer(key: &str) -> String {
    format!("Bearer {key}")
}

/// Keeps a token count when `usage` has one. Some services tell it in parts.
pub fn count(tokens: &Cell<Option<u64>>, usage: &Value, parts: &[&str]) {
    let parts = parts.iter().filter_map(|part| usage[part].as_u64());
    if let Some(all) = parts.reduce(u64::saturating_add) {
        tokens.set(Some(all));
    }
}
