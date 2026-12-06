//! `xeb migrate`, run as the real program.

mod common;

use std::process::{Command, Output};

use common::{new_database, raw_pool};
use xeb::config::Settings;

fn run_migrate(settings: &Settings, password: &str) -> Output {
    run_migrate_with_keys(
        settings,
        password,
        settings.encryption_key.expose(),
        settings.hash_key.expose(),
    )
}

fn run_migrate_with_keys(
    settings: &Settings,
    password: &str,
    encryption: &str,
    hash: &str,
) -> Output {
    let db = &settings.database;
    Command::new(env!("CARGO_BIN_EXE_xeb"))
        .arg("migrate")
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

#[tokio::test]
async fn migrate_builds_the_schema_and_a_second_run_changes_nothing() {
    let settings = new_database().await;
    let password = settings.database.password.expose().to_string();

    let first = run_migrate(&settings, &password);
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert!(String::from_utf8_lossy(&first.stdout).contains("schema is up to date"));
    let pool = raw_pool(&settings).await;
    let tables = |pool| async move {
        sqlx::query_scalar::<_, String>(
            "SELECT table_name::text FROM information_schema.tables WHERE table_schema = 'public' ORDER BY 1",
        )
        .fetch_all(&pool)
        .await
        .unwrap()
    };
    let before = tables(pool.clone()).await;
    assert!(before.contains(&"configs".to_string()), "{before:?}");

    let second = run_migrate(&settings, &password);
    assert!(
        second.status.success(),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert_eq!(before, tables(pool).await);
}

#[tokio::test]
async fn migrate_with_missing_settings_names_them_and_fails() {
    let output = Command::new(env!("CARGO_BIN_EXE_xeb"))
        .arg("migrate")
        .env_clear()
        .output()
        .expect("run xeb");
    assert!(!output.status.success());
    let message = String::from_utf8_lossy(&output.stderr);
    assert!(
        message.contains("POSTGRES_HOST") && message.contains("XEB_HASH_KEY"),
        "{message}"
    );
}

#[tokio::test]
async fn migrate_with_a_wrong_password_fails_without_printing_it() {
    let settings = new_database().await;
    let wrong = "wrong-password-7c1d9e";
    let output = run_migrate(&settings, wrong);
    assert!(!output.status.success());
    let shown = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!shown.contains(wrong), "{shown}");
    assert!(
        !shown.contains(settings.database.password.expose()),
        "{shown}"
    );
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

#[tokio::test]
async fn migrate_writes_the_key_check_once_and_then_confirms_it() {
    let settings = new_database().await;
    let password = settings.database.password.expose().to_string();
    assert!(stdout(&run_migrate(&settings, &password)).contains("key check written"));
    assert!(stdout(&run_migrate(&settings, &password)).contains("key check matches"));
}

#[tokio::test]
async fn migrate_with_a_short_key_fails_and_writes_nothing() {
    let settings = new_database().await;
    let password = settings.database.password.expose().to_string();
    let output = run_migrate_with_keys(
        &settings,
        &password,
        "too-short",
        settings.hash_key.expose(),
    );
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("XEB_ENCRYPTION_KEY"));
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.tables WHERE table_schema = 'public'",
    )
    .fetch_all(&raw_pool(&settings).await)
    .await
    .unwrap();
    assert!(tables.is_empty(), "a refused start created {tables:?}");
}

#[tokio::test]
async fn migrate_with_the_wrong_keys_fails_and_changes_nothing() {
    let settings = new_database().await;
    let password = settings.database.password.expose().to_string();
    assert!(run_migrate(&settings, &password).status.success());
    let pool = raw_pool(&settings).await;
    let snapshot = || async {
        sqlx::query_as::<_, (Vec<u8>, Vec<u8>, String)>(
            "SELECT encrypted, hashed, created_at::text FROM key_check",
        )
        .fetch_all(&pool)
        .await
        .unwrap()
    };
    let before = snapshot().await;

    let wrong = "a-completely-different-key-0123456789ab";
    let output = run_migrate_with_keys(&settings, &password, wrong, settings.hash_key.expose());
    assert!(!output.status.success());
    let shown = String::from_utf8_lossy(&output.stderr).to_string();
    assert!(shown.contains("do not match"), "{shown}");
    assert!(
        !shown.contains(wrong) && !shown.contains(settings.encryption_key.expose()),
        "{shown}"
    );
    assert_eq!(snapshot().await, before);
}
