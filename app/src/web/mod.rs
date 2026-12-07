//! The web server: the verification pages and `/healthz`.

mod address;
pub mod captcha;
mod pages;
mod submit;

use std::future::Future;
use std::sync::Arc;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use tokio::net::TcpListener;

use crate::config::WebSettings;
use crate::store::Store;

/// What every request handler can reach.
#[derive(Clone)]
pub struct AppState {
    pub store: Store,
    pub settings: Arc<WebSettings>,
    pub http: reqwest::Client,
}

impl AppState {
    pub fn new(store: Store, settings: WebSettings) -> Result<Self, reqwest::Error> {
        Ok(Self {
            store,
            settings: Arc::new(settings),
            http: captcha::client()?,
        })
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/", get(pages::hcaptcha_page))
        .route("/verify/index.php", get(pages::hcaptcha_page))
        .route("/verify/index_recaptcha.php", get(pages::recaptcha_page))
        .route(
            "/verify/verify.php",
            get(submit::hcaptcha).post(submit::hcaptcha),
        )
        .route(
            "/verify/verify_recaptcha.php",
            get(submit::recaptcha).post(submit::recaptcha),
        )
        .route("/verify/xga.breathe.css", get(pages::stylesheet_breathe))
        .route("/verify/xga.nav.css", get(pages::stylesheet_nav))
        .route("/verify/xayrga.png", get(pages::logo))
        .with_state(state)
}

/// Serves until `shutdown` completes, letting requests in progress finish.
pub async fn serve(
    listener: TcpListener,
    state: AppState,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    axum::serve(listener, router(state))
        .with_graceful_shutdown(shutdown)
        .await
}

/// Success only if the database answers. The reason goes to the log, not to the caller.
async fn healthz(State(state): State<AppState>) -> (StatusCode, &'static str) {
    match state.store.ping().await {
        Ok(()) => (StatusCode::OK, "ok"),
        Err(error) => {
            tracing::warn!(%error, "the database did not answer");
            (StatusCode::SERVICE_UNAVAILABLE, "unavailable")
        }
    }
}
