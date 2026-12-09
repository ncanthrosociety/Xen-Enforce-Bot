//! Settings, read from the environment. Errors name the setting and what is wrong with it,
//! never its value.

use std::fmt;
use std::net::SocketAddr;

use crate::crypto::{Key, MIN_KEY_BYTES, Secret};

const DEFAULT_PORT: u16 = 5432;
const DEFAULT_LISTEN: &str = "0.0.0.0:8080";

/// Everything the program needs from its environment.
///
/// The program connects as `XEB_DB_USER`, an ordinary account. The database
/// administrator's `POSTGRES_USER` and `POSTGRES_PASSWORD` belong to the database
/// container; the program does not read them.
#[derive(Debug, Clone)]
pub struct Settings {
    pub database: DatabaseSettings,
    pub encryption_key: Key,
    pub hash_key: Key,
}

#[derive(Debug, Clone)]
pub struct DatabaseSettings {
    pub host: String,
    pub port: u16,
    pub name: String,
    pub user: String,
    pub password: Secret,
}

/// One thing wrong with the settings.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Problem {
    #[error("{0} is not set")]
    Missing(&'static str),
    #[error("{0} must be a port number from 1 to 65535")]
    BadPort(&'static str),
    #[error("{0} must be an address and port such as 0.0.0.0:8080")]
    BadAddress(&'static str),
    #[error("{0} must be at least {MIN_KEY_BYTES} bytes")]
    KeyTooShort(&'static str),
}

/// Every problem found, so one run shows them all.
#[derive(Debug, PartialEq, Eq)]
pub struct ConfigError(pub Vec<Problem>);

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the settings are not usable:")?;
        for problem in &self.0 {
            write!(f, "\n  - {problem}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ConfigError {}

impl Settings {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Reads settings through `lookup`, so tests need not touch the real environment.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let mut problems = Vec::new();
        let mut text = |name: &'static str| match lookup(name).filter(|v| !v.is_empty()) {
            Some(value) => Some(value),
            None => {
                problems.push(Problem::Missing(name));
                None
            }
        };

        let host = text("POSTGRES_HOST");
        let port_text = lookup("POSTGRES_PORT").filter(|v| !v.is_empty());
        let name = text("POSTGRES_DB");
        let user = text("XEB_DB_USER");
        let password = text("XEB_DB_PASSWORD");
        let encryption = text("XEB_ENCRYPTION_KEY");
        let hash = text("XEB_HASH_KEY");

        let port = match port_text {
            None => Some(DEFAULT_PORT),
            Some(value) => match value.parse::<u16>() {
                Ok(port) if port != 0 => Some(port),
                _ => {
                    problems.push(Problem::BadPort("POSTGRES_PORT"));
                    None
                }
            },
        };
        let mut key = |name: &'static str, value: Option<String>| {
            let value = value?;
            Key::new(value)
                .map_err(|_| problems.push(Problem::KeyTooShort(name)))
                .ok()
        };
        let encryption_key = key("XEB_ENCRYPTION_KEY", encryption);
        let hash_key = key("XEB_HASH_KEY", hash);

        match (host, port, name, user, password, encryption_key, hash_key) {
            (Some(host), Some(port), Some(name), Some(user), Some(password), Some(e), Some(h)) => {
                Ok(Settings {
                    database: DatabaseSettings {
                        host,
                        port,
                        name,
                        user,
                        password: Secret::new(password),
                    },
                    encryption_key: e,
                    hash_key: h,
                })
            }
            _ => Err(ConfigError(problems)),
        }
    }
}

/// A CAPTCHA service's keys: the site key is public, the secret is not.
#[derive(Debug, Clone)]
pub struct Captcha {
    pub sitekey: String,
    pub secret: Secret,
    /// Where a token is checked. Only the tests change it.
    pub verify_url: String,
}

pub const HCAPTCHA_VERIFY_URL: &str = "https://api.hcaptcha.com/siteverify";
pub const RECAPTCHA_VERIFY_URL: &str = "https://www.google.com/recaptcha/api/siteverify";

/// What `xeb serve` needs besides the database settings.
#[derive(Debug, Clone)]
pub struct WebSettings {
    pub listen: SocketAddr,
    pub hcaptcha: Captcha,
    /// Offered only when both of its keys are set.
    pub recaptcha: Option<Captcha>,
}

impl WebSettings {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let mut problems = Vec::new();
        let get = |name: &str| lookup(name).filter(|v| !v.is_empty());
        let mut required = |name: &'static str| {
            let value = get(name);
            if value.is_none() {
                problems.push(Problem::Missing(name));
            }
            value
        };
        let sitekey = required("XEN_HCAPTCHA_SITEKEY");
        let secret = required("XEN_HCAPTCHA_SECRET");

        let listen = match get("XEB_LISTEN") {
            None => DEFAULT_LISTEN.parse().ok(),
            Some(value) => match value.parse::<SocketAddr>() {
                Ok(address) => Some(address),
                Err(_) => {
                    problems.push(Problem::BadAddress("XEB_LISTEN"));
                    None
                }
            },
        };
        let recaptcha = match (get("XEN_RECAPTCHA_SITEKEY"), get("XEN_RECAPTCHA_SECRET")) {
            (Some(sitekey), Some(secret)) => Some(Captcha {
                sitekey,
                secret: Secret::new(secret),
                verify_url: get("XEN_RECAPTCHA_VERIFY_URL")
                    .unwrap_or_else(|| RECAPTCHA_VERIFY_URL.to_string()),
            }),
            _ => None,
        };

        match (listen, sitekey, secret) {
            (Some(listen), Some(sitekey), Some(secret)) => Ok(WebSettings {
                listen,
                hcaptcha: Captcha {
                    sitekey,
                    secret: Secret::new(secret),
                    verify_url: get("XEN_HCAPTCHA_VERIFY_URL")
                        .unwrap_or_else(|| HCAPTCHA_VERIFY_URL.to_string()),
                },
                recaptcha,
            }),
            _ => Err(ConfigError(problems)),
        }
    }
}

/// What the bot needs. The names are the ones the old bot used.
#[derive(Debug, Clone)]
pub struct BotSettings {
    pub token: Secret,
    /// Another Telegram server, for tests.
    pub api_base: Option<String>,
    /// The verification link, with `%s` where the link ID goes.
    pub endpoint: String,
    /// The file of blocked phrases, if there is one.
    pub phrases_file: Option<String>,
}

impl BotSettings {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let get = |name: &str| lookup(name).filter(|v| !v.is_empty());
        match (get("TGAPIKey"), get("APIEndpoint")) {
            (Some(token), Some(endpoint)) => Ok(BotSettings {
                token: Secret::new(token),
                api_base: get("TGAPIBase"),
                endpoint,
                phrases_file: get("XEB_PHRASES_FILE"),
            }),
            (token, endpoint) => {
                let missing = [
                    ("TGAPIKey", token.is_none()),
                    ("APIEndpoint", endpoint.is_none()),
                ];
                Err(ConfigError(
                    missing
                        .into_iter()
                        .filter(|(_, absent)| *absent)
                        .map(|(name, _)| Problem::Missing(name))
                        .collect(),
                ))
            }
        }
    }
}
