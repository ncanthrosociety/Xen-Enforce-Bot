//! The two form handlers. A member is verified only when the CAPTCHA service says yes;
//! every other outcome leaves the record alone and sends the visitor back to the page.

use std::time::{SystemTime, UNIX_EPOCH};

use axum::body::Bytes;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::{Redirect, Response};

use super::address::visitor_address;
use super::pages::{Provider, no_store, parse_pairs, single_value, unavailable};
use super::{AppState, captcha};

fn back(page: &str, actid: &str, status: &str) -> Response {
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair("actid", actid)
        .append_pair("status", status)
        .finish();
    no_store(Redirect::to(&format!("./{page}?{query}")))
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

async fn submit(
    state: &AppState,
    provider: Provider,
    headers: &HeaderMap,
    body: &Bytes,
) -> Response {
    let (page, token_field, captcha_settings) = match provider {
        Provider::HCaptcha => (
            "index.php",
            "h-captcha-response",
            Some(&state.settings.hcaptcha),
        ),
        Provider::ReCaptcha => (
            "index_recaptcha.php",
            "g-recaptcha-response",
            state.settings.recaptcha.as_ref(),
        ),
    };
    let pairs = parse_pairs(std::str::from_utf8(body).ok());
    let actid = single_value(&pairs, "actid").unwrap_or_default();
    let Some(settings) = captcha_settings else {
        return back("index.php", &actid, "");
    };
    let token = single_value(&pairs, token_field).unwrap_or_default();
    if token.is_empty() {
        return back(page, &actid, "no-token");
    }
    let mut fields = vec![
        ("secret", settings.secret.expose()),
        ("response", token.as_str()),
    ];
    if matches!(provider, Provider::HCaptcha) && !settings.sitekey.is_empty() {
        // Rejects tokens that were issued for some other site.
        fields.push(("sitekey", settings.sitekey.as_str()));
    }
    let address = visitor_address(headers).map(|a| a.to_string());
    if let Some(address) = &address {
        fields.push(("remoteip", address.as_str()));
    }
    if !captcha::accepts(&state.http, &settings.verify_url, &fields).await {
        return back(page, &actid, "failed");
    }
    // An unknown link changes nothing; the page then says the key is not valid.
    match state.store.mark_verified(&actid, now()).await {
        Ok(_) => back(page, &actid, "ok"),
        Err(error) => {
            tracing::warn!(%error, "marking a member verified failed");
            unavailable()
        }
    }
}

pub async fn hcaptcha(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    submit(&state, Provider::HCaptcha, &headers, &body).await
}

pub async fn recaptcha(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    submit(&state, Provider::ReCaptcha, &headers, &body).await
}
