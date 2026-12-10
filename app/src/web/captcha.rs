//! Asking a CAPTCHA service whether a token is good. Anything but a clear yes is a no.

use std::time::Duration;

/// The longest answer read from a service.
const MAX_ANSWER_BYTES: usize = 64 * 1024;

/// One client for every check: trusts the system's certificates, gives up after 15 seconds
/// and follows no redirects.
pub fn client() -> Result<reqwest::Client, reqwest::Error> {
    client_with_timeout(Duration::from_secs(15))
}

/// Like [`client`] with another time limit, so tests need not wait 15 seconds.
pub fn client_with_timeout(timeout: Duration) -> Result<reqwest::Client, reqwest::Error> {
    reqwest::Client::builder()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .build()
}

/// Sends `fields` form encoded, so a value holding `&` or `=` stays one value.
/// True only if the service answers 200 with JSON whose `success` is exactly `true`.
/// The reason for a no is logged without the token.
pub async fn accepts(client: &reqwest::Client, url: &str, fields: &[(&str, &str)]) -> bool {
    let body = form_urlencoded::Serializer::new(String::new())
        .extend_pairs(fields)
        .finish();
    let sent = client
        .post(url)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await;
    let mut response = match sent {
        Ok(response) => response,
        Err(error) => {
            // Without the url's query, which could carry nothing secret but is not needed.
            tracing::warn!(%error, "the captcha service could not be asked");
            return false;
        }
    };
    if !response.status().is_success() {
        tracing::warn!(status = %response.status(), "the captcha service refused the request");
        return false;
    }
    let mut answer = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                answer.extend_from_slice(&chunk);
                if answer.len() > MAX_ANSWER_BYTES {
                    tracing::warn!("the captcha service's answer is too long");
                    return false;
                }
            }
            Ok(None) => break,
            Err(error) => {
                tracing::warn!(%error, "the captcha service's answer could not be read");
                return false;
            }
        }
    }
    match serde_json::from_slice::<serde_json::Value>(&answer) {
        Ok(verdict) => verdict.get("success") == Some(&serde_json::Value::Bool(true)),
        Err(_) => {
            tracing::warn!("the captcha service's answer is not JSON");
            false
        }
    }
}
