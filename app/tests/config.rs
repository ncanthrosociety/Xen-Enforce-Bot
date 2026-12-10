//! Settings come from the environment; mistakes are named, secrets never printed.

use std::collections::HashMap;

use xeb::config::Settings;

const ENCRYPTION_KEY: &str = "test-only-encryption-key-0123456789abcdef";
const HASH_KEY: &str = "test-only-hash-key-0123456789abcdefghijkl";
const DB_PASSWORD: &str = "test-only-db-password";

fn complete() -> HashMap<&'static str, String> {
    HashMap::from([
        ("POSTGRES_HOST", "database".to_string()),
        ("POSTGRES_PORT", "5433".to_string()),
        ("POSTGRES_DB", "xeb".to_string()),
        ("XEB_DB_USER", "xeb_app".to_string()),
        ("XEB_DB_PASSWORD", DB_PASSWORD.to_string()),
        ("XEB_ENCRYPTION_KEY", ENCRYPTION_KEY.to_string()),
        ("XEB_HASH_KEY", HASH_KEY.to_string()),
    ])
}

fn load(env: &HashMap<&'static str, String>) -> Result<Settings, String> {
    Settings::from_lookup(|name| env.get(name).cloned()).map_err(|e| e.to_string())
}

#[test]
fn complete_settings_load() {
    let settings = load(&complete()).unwrap();
    assert_eq!(settings.database.host, "database");
    assert_eq!(settings.database.port, 5433);
    assert_eq!(settings.database.name, "xeb");
    assert_eq!(settings.database.user, "xeb_app");
    assert_eq!(settings.database.password.expose(), DB_PASSWORD);
    assert_eq!(settings.encryption_key.expose(), ENCRYPTION_KEY);
    assert_eq!(settings.hash_key.expose(), HASH_KEY);
}

#[test]
fn the_port_defaults_to_the_standard_one() {
    let mut env = complete();
    env.remove("POSTGRES_PORT");
    assert_eq!(load(&env).unwrap().database.port, 5432);
}

#[test]
fn a_missing_setting_is_named() {
    let mut env = complete();
    env.remove("XEB_HASH_KEY");
    let message = load(&env).unwrap_err();
    assert!(message.contains("XEB_HASH_KEY"), "{message}");
}

#[test]
fn every_missing_setting_is_named_at_once() {
    let mut env = complete();
    env.remove("POSTGRES_HOST");
    env.remove("XEB_DB_PASSWORD");
    let message = load(&env).unwrap_err();
    assert!(message.contains("POSTGRES_HOST"), "{message}");
    assert!(message.contains("XEB_DB_PASSWORD"), "{message}");
}

#[test]
fn an_empty_setting_counts_as_missing() {
    let mut env = complete();
    env.insert("POSTGRES_DB", String::new());
    let message = load(&env).unwrap_err();
    assert!(message.contains("POSTGRES_DB"), "{message}");
}

#[test]
fn an_unreadable_port_is_named() {
    let mut env = complete();
    env.insert("POSTGRES_PORT", "five".to_string());
    let message = load(&env).unwrap_err();
    assert!(message.contains("POSTGRES_PORT"), "{message}");
}

#[test]
fn keys_under_32_bytes_are_refused() {
    for name in ["XEB_ENCRYPTION_KEY", "XEB_HASH_KEY"] {
        let mut env = complete();
        let short = "s".repeat(31);
        env.insert(name, short.clone());
        let message = load(&env).unwrap_err();
        assert!(
            message.contains(name) && message.contains("32"),
            "{message}"
        );
        assert!(
            !message.contains(&short),
            "the key itself was printed: {message}"
        );
    }
}

#[test]
fn a_key_of_exactly_32_bytes_is_accepted() {
    let mut env = complete();
    env.insert("XEB_HASH_KEY", "k".repeat(32));
    assert!(load(&env).is_ok());
}

#[test]
fn key_length_counts_bytes_not_characters() {
    let mut env = complete();
    env.insert("XEB_HASH_KEY", "é".repeat(16)); // 16 characters, 32 bytes
    assert!(load(&env).is_ok());
    env.insert("XEB_HASH_KEY", "é".repeat(15)); // 15 characters, 30 bytes
    assert!(load(&env).is_err());
}

#[test]
fn secrets_print_as_redacted_even_in_debug_output() {
    let settings = load(&complete()).unwrap();
    let printed = format!("{settings:?} {settings:#?}");
    for secret in [ENCRYPTION_KEY, HASH_KEY, DB_PASSWORD] {
        assert!(!printed.contains(secret), "a secret was printed: {printed}");
    }
    assert!(printed.contains("[redacted]"), "{printed}");
    // Ordinary settings stay readable.
    assert!(
        printed.contains("database") && printed.contains("xeb_app"),
        "{printed}"
    );
}

#[test]
fn a_wrong_value_is_never_echoed_in_an_error() {
    let mut env = complete();
    env.insert("POSTGRES_PORT", "not-a-port-9f8e7d".to_string());
    // Ports are not secret, but errors carry names and reasons, not values.
    let message = load(&env).unwrap_err();
    assert!(!message.contains("9f8e7d"), "{message}");
}
