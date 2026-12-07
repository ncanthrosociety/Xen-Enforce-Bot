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

/// A connection as the database administrator, for creating and dropping databases.
pub async fn admin_connection() -> sqlx::PgConnection {
    let admin = PgConnectOptions::new()
        .host(&env("TEST_DB_HOST"))
        .port(
            env("TEST_DB_PORT")
                .parse()
                .expect("TEST_DB_PORT is a number"),
        )
        .database("postgres")
        .username(&env("TEST_ADMIN_USER"))
        .password(&env("TEST_ADMIN_PASSWORD"));
    sqlx::ConnectOptions::connect(&admin)
        .await
        .expect("admin connection")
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

/// One plain HTTP/1.1 GET to a running server: (status, body).
pub async fn get(addr: std::net::SocketAddr, path: &str) -> (u16, String) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
    let request = format!("GET {path} HTTP/1.1\r\nHost: test\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.expect("send");
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.expect("read");
    let text = String::from_utf8_lossy(&raw).to_string();
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .expect("a status line");
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
    (status, body)
}

/// A response with its headers (names in lower case).
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

/// Like [`get`], keeping the headers.
pub async fn get_full(addr: std::net::SocketAddr, path: &str) -> Response {
    exchange(
        addr,
        format!("GET {path} HTTP/1.1\r\nHost: test\r\nConnection: close\r\n\r\n"),
    )
    .await
}

/// One form submission; `body` is sent exactly as given.
pub async fn post_form(addr: std::net::SocketAddr, path: &str, body: &str) -> Response {
    exchange(
        addr,
        format!(
            "POST {path} HTTP/1.1\r\nHost: test\r\nConnection: close\r\n\
             Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        ),
    )
    .await
}

async fn exchange(addr: std::net::SocketAddr, request: String) -> Response {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
    stream.write_all(request.as_bytes()).await.expect("send");
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.expect("read");
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let mut lines = head.lines();
    let status = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .expect("a status line");
    let headers = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(n, v)| (n.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    Response {
        status,
        headers,
        body: body.to_string(),
    }
}
