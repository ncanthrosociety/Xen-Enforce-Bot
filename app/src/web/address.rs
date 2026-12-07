//! The visitor's address, as reported by nginx. nginx works it out from the trusted proxy
//! and puts it, alone, in `X-Real-IP`; the program only checks it is an IP address.
//! It is sent to the CAPTCHA service and never stored or logged.

use std::net::IpAddr;

use axum::http::HeaderMap;

/// The address in the one `X-Real-IP` header, if there is exactly one and it is nothing
/// but an IP address. Anything else leaves the address out.
pub fn visitor_address(headers: &HeaderMap) -> Option<IpAddr> {
    let mut values = headers.get_all("x-real-ip").iter();
    let value = values.next()?;
    if values.next().is_some() {
        return None;
    }
    value.to_str().ok()?.parse().ok()
}
