//! Test support: each test gets its own empty database on the test PostgreSQL, owned by
//! the program's ordinary account. Everything here uses throwaway test values.
#![allow(dead_code)]

use std::sync::atomic::{AtomicUsize, Ordering};

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{Executor, PgPool};
use xeb::config::Settings;
use xeb::store::Store;

pub const ENCRYPTION_KEY: &str = "test-only-encryption-key-0123456789abcdef";
pub const HASH_KEY: &str = "test-only-hash-key-0123456789abcdefghijkl";

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn env(name: &str) -> String {
    std::env::var(name)
        .unwrap_or_else(|_| panic!("{name} is not set; run the tests with ./tests/rust.sh"))
}

/// Creates a new empty database and returns settings that point at it.
pub async fn new_database() -> Settings {
    let name = format!(
        "xeb_test_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    );
    let host = env("TEST_DB_HOST");
    let port: u16 = env("TEST_DB_PORT")
        .parse()
        .expect("TEST_DB_PORT is a number");
    let app_user = env("XEB_DB_USER");

    let admin = PgConnectOptions::new()
        .host(&host)
        .port(port)
        .database("postgres")
        .username(&env("TEST_ADMIN_USER"))
        .password(&env("TEST_ADMIN_PASSWORD"));
    let mut connection = sqlx::ConnectOptions::connect(&admin)
        .await
        .expect("admin connection");
    connection
        // Identifiers cannot be bound parameters. Both names come from this test, not from input.
        .execute(sqlx::AssertSqlSafe(format!(
            r#"CREATE DATABASE "{name}" OWNER "{app_user}""#
        )))
        .await
        .expect("create the test database");

    let values = [
        ("POSTGRES_HOST", host),
        ("POSTGRES_PORT", port.to_string()),
        ("POSTGRES_DB", name),
        ("XEB_DB_USER", app_user),
        ("XEB_DB_PASSWORD", env("XEB_DB_PASSWORD")),
        ("XEB_ENCRYPTION_KEY", ENCRYPTION_KEY.to_string()),
        ("XEB_HASH_KEY", HASH_KEY.to_string()),
    ];
    Settings::from_lookup(|key| {
        values
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.clone())
    })
    .expect("test settings")
}

/// A store on a new database with the schema applied.
pub async fn migrated_store() -> Store {
    let settings = new_database().await;
    let store = Store::connect(&settings).await.expect("connect");
    store.migrate().await.expect("migrate");
    store
}

/// Like [`migrated_store`], also returning the settings, to reach the same database another way.
pub async fn migrated_store_and_settings() -> (Store, Settings) {
    let settings = new_database().await;
    let store = Store::connect(&settings).await.expect("connect");
    store.migrate().await.expect("migrate");
    (store, settings)
}

/// A plain connection pool to the same database, for checks that look beneath the store.
pub async fn raw_pool(settings: &Settings) -> PgPool {
    let db = &settings.database;
    let options = PgConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    PgPoolOptions::new()
        .max_connections(2)
        .connect_with(options)
        .await
        .expect("raw pool")
}

/// Every row of every table that could hold user data, as text, for checking that nothing
/// readable is stored.
pub async fn dump_of_all_tables(pool: &PgPool) -> String {
    let mut dump = String::new();
    for table in [
        "verify",
        "verify_attempts",
        "removals",
        "blacklist",
        "cleanup",
        "key_check",
    ] {
        // Table names come from this list, not from input.
        let rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT row_to_json(t)::text FROM {table} t"
        )))
        .fetch_all(pool)
        .await
        .expect("dump a table");
        dump.push_str(&rows.join("\n"));
    }
    dump
}

/// Fails if any of the values appears in the dump, as text or as the bytes a `bytea` column
/// would show if the value were stored in clear.
pub fn assert_none_in(dump: &str, values: &[String]) {
    assert!(
        dump.contains("\"group_id\""),
        "the dump is empty, so this proves nothing"
    );
    for clear in values {
        let as_hex: String = clear.bytes().map(|b| format!("{b:02x}")).collect();
        assert!(!dump.contains(clear), "{clear} appears in the raw tables");
        assert!(
            !dump.contains(&as_hex),
            "{clear} appears in the raw tables as bytes"
        );
    }
}
