//! A small client for the Telegram Bot API: only what the bot uses, no framework.
//!
//! **The token is part of every request's address.** No error or log line made here holds
//! that address, and whatever text comes back is scrubbed of the token.

mod error;
mod methods;
mod types;

use std::fmt;
use std::time::Duration;

use serde_json::Value;

pub use error::TelegramError;
pub use methods::{Ban, ParseMode, Permissions};
pub use types::{Chat, ChatMember, Message, Update, User};

use crate::crypto::Secret;

/// Where Telegram is, unless `TGAPIBase` says otherwise (tests).
pub const DEFAULT_BASE: &str = "https://api.telegram.org";
/// How long Telegram is asked to hold a `getUpdates` open.
pub const POLL_SECONDS: u64 = 25;
/// How long any request may take: longer than a long poll.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(40);
/// A slow-down shorter than this is waited for and the request retried once.
const MAX_WAIT_SECONDS: u64 = 30;
/// The longest answer read.
const MAX_ANSWER_BYTES: usize = 8 * 1024 * 1024;
/// The longest reason kept from an answer.
const MAX_REASON_CHARS: usize = 200;

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    base: String,
    token: Secret,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Client([redacted])")
    }
}

impl Client {
    pub fn new(base: Option<&str>, token: Secret) -> Result<Self, reqwest::Error> {
        Self::with_timeout(base, token, REQUEST_TIMEOUT)
    }

    /// Like [`Client::new`] with another time limit, so tests need not wait.
    pub fn with_timeout(
        base: Option<&str>,
        token: Secret,
        timeout: Duration,
    ) -> Result<Self, reqwest::Error> {
        let http = reqwest::Client::builder()
            .timeout(timeout)
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        let base = base
            .unwrap_or(DEFAULT_BASE)
            .trim_end_matches('/')
            .to_string();
        Ok(Self { http, base, token })
    }

    /// Calls a method and returns its `result`. Every failure is logged with the method and
    /// reason. A request to slow down for a short while is obeyed and retried once.
    pub async fn call(
        &self,
        method: &'static str,
        params: &[(&str, &str)],
    ) -> Result<Value, TelegramError> {
        let mut outcome = self.once(method, params).await;
        if let Err(TelegramError::Refused {
            retry_after: Some(seconds),
            ..
        }) = &outcome
            && *seconds < MAX_WAIT_SECONDS
        {
            tracing::warn!(method, seconds, "Telegram asked the bot to slow down");
            tokio::time::sleep(Duration::from_secs(*seconds)).await;
            outcome = self.once(method, params).await;
        }
        if let Err(error) = &outcome {
            tracing::warn!(%error, "a Telegram request failed");
        }
        outcome
    }

    async fn once(
        &self,
        method: &'static str,
        params: &[(&str, &str)],
    ) -> Result<Value, TelegramError> {
        let body = form_urlencoded::Serializer::new(String::new())
            .extend_pairs(params)
            .finish();
        let url = format!("{}/bot{}/{method}", self.base, self.token.expose());
        let mut response = self
            .http
            .post(url)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .await
            .map_err(|e| self.network(method, e))?;
        let status = response.status().as_u16();
        let unreadable = TelegramError::Unreadable { method, status };
        let mut answer = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| self.network(method, e))?
        {
            answer.extend_from_slice(&chunk);
            if answer.len() > MAX_ANSWER_BYTES {
                return Err(unreadable);
            }
        }
        let Ok(mut answer) = serde_json::from_slice::<Value>(&answer) else {
            return Err(unreadable);
        };
        match answer.get("ok").and_then(Value::as_bool) {
            Some(true) => answer.get_mut("result").map(Value::take).ok_or(unreadable),
            Some(false) => Err(TelegramError::Refused {
                method,
                code: answer
                    .get("error_code")
                    .and_then(Value::as_i64)
                    .unwrap_or_else(|| i64::from(status)),
                reason: self.scrub(
                    answer
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or("no reason given"),
                ),
                retry_after: answer
                    .pointer("/parameters/retry_after")
                    .and_then(Value::as_u64),
            }),
            None => Err(unreadable),
        }
    }

    /// The failure and its causes as text, without the address.
    fn network(&self, method: &'static str, error: reqwest::Error) -> TelegramError {
        let error = error.without_url();
        let mut reason = error.to_string();
        let mut source = std::error::Error::source(&error);
        while let Some(inner) = source {
            reason.push_str(": ");
            reason.push_str(&inner.to_string());
            source = inner.source();
        }
        TelegramError::Network {
            method,
            reason: self.scrub(&reason),
        }
    }

    fn scrub(&self, text: &str) -> String {
        let token = self.token.expose();
        let clean = if token.is_empty() {
            text.to_string()
        } else {
            text.replace(token, "[redacted]")
        };
        clean.chars().take(MAX_REASON_CHARS).collect()
    }
}
