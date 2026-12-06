//! `xeb migrate`, run as the real program.

mod common;

use std::process::{Command, Output};

use common::{new_database, raw_pool};
use xeb::config::Settings;

fn run_migrate(settings: &Settings, password: &str) -> Output {
    let db = &settings.database;
    Command::new(env!("CARGO_BIN_EXE_xeb"))
        .arg("migrate")
        .env_clear()
        .env("POSTGRES_HOST", &db.host)
        .env("POSTGRES_PORT", db.port.to_string())
        .env("POSTGRES_DB", &db.name)
        .env("XEB_DB_USER", &db.user)
        .env("XEB_DB_PASSWORD", password)
        .env("XEB_ENCRYPTION_KEY", settings.encryption_key.expose())
        .env("XEB_HASH_KEY", settings.hash_key.expose())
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
