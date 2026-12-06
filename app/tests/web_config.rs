//! Web settings come from the environment; mistakes are named, secrets never printed.

use std::collections::HashMap;

use xeb::config::WebSettings;

fn complete() -> HashMap<&'static str, String> {
    HashMap::from([
        ("XEN_HCAPTCHA_SITEKEY", "test-sitekey".to_string()),
        (
            "XEN_HCAPTCHA_SECRET",
            "test-hcaptcha-secret-value".to_string(),
        ),
    ])
}

fn load(env: &HashMap<&'static str, String>) -> Result<WebSettings, String> {
    WebSettings::from_lookup(|name| env.get(name).cloned()).map_err(|e| e.to_string())
}

#[test]
fn minimal_settings_load_with_the_default_address_and_no_recaptcha() {
    let settings = load(&complete()).unwrap();
    assert_eq!(settings.listen.to_string(), "0.0.0.0:8080");
    assert_eq!(settings.hcaptcha.sitekey, "test-sitekey");
    assert_eq!(
        settings.hcaptcha.secret.expose(),
        "test-hcaptcha-secret-value"
    );
    assert!(settings.recaptcha.is_none());
}

#[test]
fn the_listen_address_can_be_chosen() {
    let mut env = complete();
    env.insert("XEB_LISTEN", "127.0.0.1:9000".to_string());
    assert_eq!(load(&env).unwrap().listen.to_string(), "127.0.0.1:9000");
}

#[test]
fn a_bad_listen_address_is_named() {
    let mut env = complete();
    env.insert("XEB_LISTEN", "not-an-address".to_string());
    let message = load(&env).unwrap_err();
    assert!(message.contains("XEB_LISTEN"), "{message}");
    assert!(!message.contains("not-an-address"), "{message}");
}

#[test]
fn missing_hcaptcha_settings_are_named_and_stop_startup() {
    let message = load(&HashMap::new()).unwrap_err();
    assert!(message.contains("XEN_HCAPTCHA_SITEKEY"), "{message}");
    assert!(message.contains("XEN_HCAPTCHA_SECRET"), "{message}");
}

#[test]
fn recaptcha_is_on_only_when_both_its_keys_are_set() {
    for (sitekey, secret, expected) in [
        (Some("rc-site"), Some("rc-secret"), true),
        (Some("rc-site"), None, false),
        (None, Some("rc-secret"), false),
        (Some(""), Some("rc-secret"), false),
        (None, None, false),
    ] {
        let mut env = complete();
        if let Some(value) = sitekey {
            env.insert("XEN_RECAPTCHA_SITEKEY", value.to_string());
        }
        if let Some(value) = secret {
            env.insert("XEN_RECAPTCHA_SECRET", value.to_string());
        }
        let settings = load(&env).unwrap();
        assert_eq!(
            settings.recaptcha.is_some(),
            expected,
            "{sitekey:?} {secret:?}"
        );
    }
}

#[test]
fn secrets_are_redacted_in_debug_output() {
    let mut env = complete();
    env.insert("XEN_RECAPTCHA_SITEKEY", "rc-site".to_string());
    env.insert("XEN_RECAPTCHA_SECRET", "rc-secret-value".to_string());
    let shown = format!("{:?}", load(&env).unwrap());
    assert!(!shown.contains("test-hcaptcha-secret-value"), "{shown}");
    assert!(!shown.contains("rc-secret-value"), "{shown}");
    assert!(shown.contains("[redacted]"), "{shown}");
}
