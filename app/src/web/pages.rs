//! The verification pages. What a page says is chosen from a fixed list by the state of the
//! record; the address can only select an entry, never supply text or claim success.

use askama::Template;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};

use super::AppState;
use crate::config::Captcha;

const NO_ID: &str = "No activation ID specified.";
const NOT_VALID: &str = "The provided activation key is not valid.";
const ALREADY: &str = "This key has already been activated.";
const SUCCESS: &str = "Successfully verified that you're not an evil robot :)";
const UNAVAILABLE: &str =
    "The verification service is unavailable. Please try again in a few minutes.";
/// The longest link ID looked up. Real ones are 32 characters; older ones are shorter.
const MAX_ID_BYTES: usize = 256;

/// The messages a submission can send the member back with, by `status`.
pub fn status_message(status: &str) -> Option<&'static str> {
    match status {
        "no-token" => Some("No captcha token received."),
        "failed" => Some("Captcha validation failed."),
        "error" => Some("Something went wrong on our side."),
        _ => None,
    }
}

/// The value of a request parameter, only if it appears exactly once.
/// `actid[]`, repeats and missing values all count as no value.
pub fn single_value(pairs: &[(String, String)], name: &str) -> Option<String> {
    let mut matching = pairs.iter().filter(|(n, _)| n == name);
    let first = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    Some(first.1.clone())
}

pub fn parse_pairs(raw: Option<&str>) -> Vec<(String, String)> {
    form_urlencoded::parse(raw.unwrap_or("").as_bytes())
        .map(|(n, v)| (n.into_owned(), v.into_owned()))
        .collect()
}

pub struct Finished {
    pub ok: bool,
    pub message: &'static str,
}

#[derive(Template)]
#[template(path = "verify.html")]
struct Page<'a> {
    script_url: &'static str,
    form_action: &'static str,
    widget_class: &'static str,
    sitekey: &'a str,
    actid: &'a str,
    finished: Option<Finished>,
    error: Option<&'static str>,
    other_page: Option<String>,
}

#[derive(Clone, Copy)]
pub enum Provider {
    HCaptcha,
    ReCaptcha,
}

impl Provider {
    fn script_url(self) -> &'static str {
        match self {
            Provider::HCaptcha => "https://js.hcaptcha.com/1/api.js",
            Provider::ReCaptcha => "https://www.google.com/recaptcha/api.js",
        }
    }
    fn form_action(self) -> &'static str {
        match self {
            Provider::HCaptcha => "/verify/verify.php",
            Provider::ReCaptcha => "/verify/verify_recaptcha.php",
        }
    }
    fn widget_class(self) -> &'static str {
        match self {
            Provider::HCaptcha => "h-captcha",
            Provider::ReCaptcha => "g-recaptcha",
        }
    }
}

enum Lookup {
    NoId,
    Unknown,
    Verified,
    Waiting,
}

async fn lookup(state: &AppState, actid: &str) -> Result<Lookup, crate::store::StoreError> {
    if actid.is_empty() {
        return Ok(Lookup::NoId);
    }
    if actid.len() > MAX_ID_BYTES {
        return Ok(Lookup::Unknown);
    }
    Ok(match state.store.challenge_verified(actid).await? {
        None => Lookup::Unknown,
        Some(true) => Lookup::Verified,
        Some(false) => Lookup::Waiting,
    })
}

pub fn unavailable() -> Response {
    (StatusCode::SERVICE_UNAVAILABLE, no_store(Html(UNAVAILABLE))).into_response()
}

pub fn no_store(body: impl IntoResponse) -> Response {
    let mut response = body.into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn show(
    state: &AppState,
    provider: Provider,
    captcha: &Captcha,
    raw: Option<&str>,
) -> Response {
    let pairs = parse_pairs(raw);
    let actid = single_value(&pairs, "actid").unwrap_or_default();
    let status = single_value(&pairs, "status").unwrap_or_default();
    let found = match lookup(state, &actid).await {
        Ok(found) => found,
        Err(error) => {
            tracing::warn!(%error, "looking up a verification failed");
            return unavailable();
        }
    };
    let (finished, error) = match found {
        Lookup::NoId => (
            Some(Finished {
                ok: false,
                message: NO_ID,
            }),
            None,
        ),
        Lookup::Unknown => (
            Some(Finished {
                ok: false,
                message: NOT_VALID,
            }),
            None,
        ),
        // Success is only ever reported from the record, never from the address.
        Lookup::Verified => {
            let message = if status == "ok" { SUCCESS } else { ALREADY };
            (Some(Finished { ok: true, message }), None)
        }
        Lookup::Waiting => (None, status_message(&status)),
    };
    let other_page = match provider {
        Provider::HCaptcha if state.settings.recaptcha.is_some() => Some(format!(
            "/verify/index_recaptcha.php?actid={}",
            form_urlencoded::byte_serialize(actid.as_bytes()).collect::<String>()
        )),
        _ => None,
    };
    let page = Page {
        script_url: provider.script_url(),
        form_action: provider.form_action(),
        widget_class: provider.widget_class(),
        sitekey: &captcha.sitekey,
        actid: &actid,
        finished,
        error,
        other_page,
    };
    match page.render() {
        Ok(html) => no_store(Html(html)),
        Err(error) => {
            tracing::error!(%error, "rendering the page failed");
            unavailable()
        }
    }
}

pub async fn hcaptcha_page(State(state): State<AppState>, RawQuery(raw): RawQuery) -> Response {
    let captcha = state.settings.hcaptcha.clone();
    show(&state, Provider::HCaptcha, &captcha, raw.as_deref()).await
}

pub async fn recaptcha_page(State(state): State<AppState>, RawQuery(raw): RawQuery) -> Response {
    let Some(captcha) = state.settings.recaptcha.clone() else {
        // Not offered: send the visitor to the page that is.
        let pairs = parse_pairs(raw.as_deref());
        let actid = single_value(&pairs, "actid").unwrap_or_default();
        let query: String = form_urlencoded::Serializer::new(String::new())
            .append_pair("actid", &actid)
            .append_pair("status", "")
            .finish();
        return no_store(Redirect::to(&format!("./index.php?{query}")));
    };
    show(&state, Provider::ReCaptcha, &captcha, raw.as_deref()).await
}

pub async fn stylesheet_breathe() -> Response {
    asset("text/css", include_bytes!("../../assets/xga.breathe.css"))
}

pub async fn stylesheet_nav() -> Response {
    asset("text/css", include_bytes!("../../assets/xga.nav.css"))
}

pub async fn logo() -> Response {
    asset("image/png", include_bytes!("../../assets/xayrga.png"))
}

fn asset(kind: &'static str, bytes: &'static [u8]) -> Response {
    (
        [
            (header::CONTENT_TYPE, kind),
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        bytes,
    )
        .into_response()
}
