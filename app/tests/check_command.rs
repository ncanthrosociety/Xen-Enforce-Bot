//! `xeb check`, run as the real program.

mod common;

use std::process::{Command, Output};

use common::{new_database, raw_pool};
use xeb::config::Settings;

fn run(settings: &Settings, password: &str, encryption: &str, hash: &str, command: &str) -> Output {
    let db = &settings.database;
    Command::new(env!("CARGO_BIN_EXE_xeb"))
        .arg(command)
        .env_clear()
        .env("POSTGRES_HOST", &db.host)
        .env("POSTGRES_PORT", db.port.to_string())
        .env("POSTGRES_DB", &db.name)
        .env("XEB_DB_USER", &db.user)
        .env("XEB_DB_PASSWORD", password)
        .env("XEB_ENCRYPTION_KEY", encryption)
        .env("XEB_HASH_KEY", hash)
        .output()
        .expect("run xeb")
}

fn check(settings: &Settings) -> Output {
    run(
        settings,
        settings.database.password.expose(),
        settings.encryption_key.expose(),
        settings.hash_key.expose(),
        "check",
    )
}

fn shown(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

async fn migrated() -> Settings {
    let settings = new_database().await;
    let done = run(
        &settings,
        settings.database.password.expose(),
        settings.encryption_key.expose(),
        settings.hash_key.expose(),
        "migrate",
    );
    assert!(done.status.success(), "{}", shown(&done));
    settings
}

#[tokio::test]
async fn check_passes_and_reports_all_three_parts() {
    let settings = migrated().await;
    let output = check(&settings);
    let text = shown(&output);
    assert!(output.status.success(), "{text}");
    for part in ["settings: ok", "database: ok", "keys: ok"] {
        assert!(text.contains(part), "missing {part:?} in {text}");
    }
}

#[tokio::test]
async fn check_with_missing_settings_fails_and_names_them() {
    let output = Command::new(env!("CARGO_BIN_EXE_xeb"))
        .arg("check")
        .env_clear()
        .output()
        .expect("run xeb");
    let text = shown(&output);
    assert!(!output.status.success());
    assert!(
        text.contains("settings: FAILED") && text.contains("XEB_HASH_KEY"),
        "{text}"
    );
}

#[tokio::test]
async fn check_with_a_wrong_password_fails_at_the_database_without_printing_it() {
    let settings = migrated().await;
    let wrong = "wrong-password-7c1d9e";
    let output = run(
        &settings,
        wrong,
        settings.encryption_key.expose(),
        settings.hash_key.expose(),
        "check",
    );
    let text = shown(&output);
    assert!(!output.status.success());
    assert!(
        text.contains("settings: ok") && text.contains("database: FAILED"),
        "{text}"
    );
    assert!(!text.contains("keys: ok"), "{text}");
    assert!(!text.contains(wrong), "{text}");
}

#[tokio::test]
async fn check_with_wrong_keys_fails_at_the_keys_without_printing_them() {
    let settings = migrated().await;
    let wrong_encryption = "forced-wrong-key-5e4d3c2b1a09f8e7d6c5b4a3";
    let wrong_hash = "a-completely-different-key-0123456789ab";
    for (encryption, hash) in [
        (wrong_encryption, settings.hash_key.expose()),
        (settings.encryption_key.expose(), wrong_hash),
    ] {
        let output = run(
            &settings,
            settings.database.password.expose(),
            encryption,
            hash,
            "check",
        );
        let text = shown(&output);
        assert!(!output.status.success(), "{text}");
        assert!(
            text.contains("database: ok") && text.contains("keys: FAILED"),
            "{text}"
        );
        assert!(
            !text.contains(wrong_encryption) && !text.contains(wrong_hash),
            "{text}"
        );
    }
}

#[tokio::test]
async fn check_on_an_empty_database_fails_and_writes_nothing() {
    let settings = new_database().await;
    let output = check(&settings);
    let text = shown(&output);
    assert!(!output.status.success(), "{text}");
    assert!(text.contains("keys: FAILED"), "{text}");
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.tables WHERE table_schema = 'public'",
    )
    .fetch_all(&raw_pool(&settings).await)
    .await
    .unwrap();
    assert!(tables.is_empty(), "check created {tables:?}");
}
