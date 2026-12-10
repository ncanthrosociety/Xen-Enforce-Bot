//! What happens when things go wrong: a database outage, wrong keys, a wrong password,
//! and the logging limits of the program's account. `./tests/rust.sh` afterwards searches
//! every log for secrets, so the failures here are provoked on purpose with known values.

mod common;

use std::path::PathBuf;
use std::time::Duration;

use common::{migrated_store_and_settings, new_database, raw_pool};
use xeb::config::Settings;
use xeb::store::{GroupId, NewVerification, Store, UserId};

const ALICE: UserId = UserId(21520579);
const GROUP: GroupId = GroupId(-1009999);
const LINK: &str = "forced-link-9d8c7b6a5f4e3d2c1b0a";

fn record() -> NewVerification<'static> {
    NewVerification {
        user: ALICE,
        group: GROUP,
        challenge: LINK,
        created_at: 1,
        expires_at: 2,
        muted: false,
        message_id: None,
        join_message_id: None,
    }
}

fn settings_with(base: &Settings, password: Option<&str>, keys: Option<(&str, &str)>) -> Settings {
    let db = &base.database;
    let (encryption, hash) = keys.unwrap_or((
        "test-only-encryption-key-0123456789abcdef",
        "test-only-hash-key-0123456789abcdefghijkl",
    ));
    let values = [
        ("POSTGRES_HOST", db.host.clone()),
        ("POSTGRES_PORT", db.port.to_string()),
        ("POSTGRES_DB", db.name.clone()),
        ("XEB_DB_USER", db.user.clone()),
        (
            "XEB_DB_PASSWORD",
            password.map_or_else(|| db.password.expose().to_string(), str::to_string),
        ),
        ("XEB_ENCRYPTION_KEY", encryption.to_string()),
        ("XEB_HASH_KEY", hash.to_string()),
    ];
    Settings::from_lookup(|k| values.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone()))
        .expect("settings")
}

#[tokio::test]
async fn a_wrong_password_is_refused_without_echoing_it() {
    let (_, good) = migrated_store_and_settings().await;
    let bad = settings_with(&good, Some("wrong-password-7c1d9e"), None);
    let error = Store::connect(&bad)
        .await
        .expect_err("connected with a wrong password");
    let text = format!("{error} / {error:?}");
    eprintln!("wrong password: {text}");
    assert!(
        !text.contains("wrong-password-7c1d9e"),
        "the password is in the error"
    );
}

#[tokio::test]
async fn wrong_keys_fail_every_read_without_echoing_the_keys() {
    let (store, good) = migrated_store_and_settings().await;
    store.initialise_keys().await.unwrap();
    store.create_verification(&record()).await.unwrap();

    // Wrong encryption key, right hash key: the record is found, then decryption fails.
    let wrong_encryption = settings_with(
        &good,
        None,
        Some((
            "forced-wrong-key-5e4d3c2b1a09f8e7d6c5b4a3",
            "test-only-hash-key-0123456789abcdefghijkl",
        )),
    );
    let other = Store::connect(&wrong_encryption).await.unwrap();
    for error in [
        other
            .require_keys()
            .await
            .err()
            .map(|e| format!("{e} / {e:?}")),
        other
            .latest_verification(ALICE, GROUP)
            .await
            .err()
            .map(|e| format!("{e} / {e:?}")),
        other
            .unfinished_verifications()
            .await
            .err()
            .map(|e| format!("{e} / {e:?}")),
    ] {
        let text = error.expect("a wrong encryption key was accepted");
        eprintln!("wrong key: {text}");
        assert!(!text.contains("forced-wrong-key"), "a key is in the error");
        assert!(!text.contains("21520579"), "a user ID is in the error");
    }

    // Wrong hash key: lookups find nothing rather than failing. That is why the program checks
    // the keys at startup and refuses to run when they do not match.
    let wrong_hash = settings_with(
        &good,
        None,
        Some((
            "test-only-encryption-key-0123456789abcdef",
            "a-completely-different-key-0123456789ab",
        )),
    );
    let other = Store::connect(&wrong_hash).await.unwrap();
    let text = format!(
        "{:?}",
        other
            .require_keys()
            .await
            .expect_err("wrong hash key passed")
    );
    assert!(
        !text.contains("a-completely-different"),
        "a key is in the error"
    );
    assert!(
        other
            .latest_verification(ALICE, GROUP)
            .await
            .unwrap()
            .is_none()
    );

    // The right keys still read the record: the failures changed nothing.
    assert!(
        store
            .latest_verification(ALICE, GROUP)
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn the_program_account_cannot_turn_logging_on() {
    let (_, settings) = migrated_store_and_settings().await;
    let pool = raw_pool(&settings).await;
    for statement in [
        "SET log_statement = 'all'",
        "SET log_min_duration_statement = 0",
        "ALTER SYSTEM SET log_statement = 'all'",
    ] {
        let result = sqlx::query(statement).execute(&pool).await;
        assert!(
            result.is_err(),
            "the program account could run: {statement}"
        );
    }
}

#[tokio::test]
async fn the_program_sessions_do_not_log_parameters() {
    // PostgreSQL lets any user change log_parameter_max_length_on_error for their own session,
    // so what protects us is that the server default is off and the program never sets it.
    let (_, settings) = migrated_store_and_settings().await;
    let pool = raw_pool(&settings).await;
    let (on_error, statements, duration): (String, String, String) = sqlx::query_as(
        "SELECT current_setting('log_parameter_max_length_on_error'), \
                current_setting('log_statement'), current_setting('log_min_duration_statement')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        (on_error.as_str(), statements.as_str(), duration.as_str()),
        ("0", "none", "-1")
    );
}

#[tokio::test]
async fn the_program_account_is_not_a_superuser() {
    let settings = new_database().await;
    let pool = raw_pool(&settings).await;
    let (superuser, createdb, createrole): (bool, bool, bool) = sqlx::query_as(
        "SELECT rolsuper, rolcreatedb, rolcreaterole FROM pg_roles WHERE rolname = current_user",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!superuser && !createdb && !createrole);
}

fn signals() -> PathBuf {
    PathBuf::from(std::env::var("SIGNAL_DIR").expect("SIGNAL_DIR (run through ./tests/rust.sh)"))
}

async fn wait_for(name: &str) {
    let path = signals().join(name);
    for _ in 0..240 {
        if path.exists() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    panic!("timed out waiting for the signal {name}");
}

fn signal(name: &str) {
    std::fs::write(signals().join(name), b"").expect("write signal");
}

/// Run only by `./tests/rust.sh`, which stops and starts the database around it.
#[tokio::test]
#[ignore = "needs ./tests/rust.sh to stop and start the database"]
async fn outage_is_reported_and_the_program_recovers() {
    let (store, _) = migrated_store_and_settings().await;
    store.initialise_keys().await.unwrap();
    store.create_verification(&record()).await.unwrap();

    signal("ready");
    wait_for("stopped").await;

    // While the database is down every call must come back as an error, not hang or panic.
    let down = async {
        assert!(store.latest_verification(ALICE, GROUP).await.is_err());
        assert!(store.add_failure(ALICE, GROUP).await.is_err());
        assert!(
            store
                .record_removal(ALICE, GROUP, "VERIFYEXPIRE", 1)
                .await
                .is_err()
        );
    };
    tokio::time::timeout(Duration::from_secs(120), down)
        .await
        .expect("a call hung while the database was down");
    signal("errors-seen");
    wait_for("started").await;

    // After it returns, the same store works again with no restart, and nothing was lost.
    let mut found = None;
    for _ in 0..60 {
        if let Ok(Some(v)) = store.latest_verification(ALICE, GROUP).await {
            found = Some(v);
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    let found = found.expect("the store never recovered");
    assert_eq!(found.user, ALICE);
    assert_eq!(store.add_failure(ALICE, GROUP).await.unwrap(), 1);
}
