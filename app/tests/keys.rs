//! pgcrypto and the key check: wrong, swapped and missing keys stop startup and write nothing.

mod common;

use std::time::Instant;

use common::{new_database, raw_pool};
use sqlx::PgPool;
use xeb::config::Settings;
use xeb::crypto::Key;
use xeb::store::{GroupId, KeyCheck, KeyInit, NewVerification, Store, StoreError, UserId};

const OTHER_KEY: &str = "a-completely-different-key-0123456789ab";

fn with_keys(settings: &Settings, encryption: &str, hash: &str) -> Settings {
    Settings {
        encryption_key: Key::new(encryption).unwrap(),
        hash_key: Key::new(hash).unwrap(),
        ..settings.clone()
    }
}

async fn migrated(settings: &Settings) -> Store {
    let store = Store::connect(settings).await.unwrap();
    store.migrate().await.unwrap();
    store
}

/// Everything in the key check table, as text, to compare before and after a refusal.
async fn snapshot(pool: &PgPool) -> Vec<(Vec<u8>, Vec<u8>, String)> {
    sqlx::query_as("SELECT encrypted, hashed, created_at::text FROM key_check")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn the_extension_is_made_by_an_account_that_is_not_the_administrator() {
    let settings = new_database().await;
    migrated(&settings).await;
    let pool = raw_pool(&settings).await;
    let installed: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pgcrypto')")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(installed);
    let (superuser, create_db, create_role): (bool, bool, bool) = sqlx::query_as(
        "SELECT rolsuper, rolcreatedb, rolcreaterole FROM pg_roles WHERE rolname = current_user",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        !superuser && !create_db && !create_role,
        "the program's account has too many rights"
    );
}

#[tokio::test]
async fn a_new_database_has_no_check_until_one_is_written() {
    let settings = new_database().await;
    let store = migrated(&settings).await;
    assert_eq!(store.check_keys().await.unwrap(), KeyCheck::Missing);
    assert!(matches!(
        store.require_keys().await,
        Err(StoreError::KeyCheckMissing)
    ));
    assert_eq!(store.initialise_keys().await.unwrap(), KeyInit::Written);
    assert_eq!(store.check_keys().await.unwrap(), KeyCheck::Matches);
    store.require_keys().await.unwrap();
    assert_eq!(
        store.initialise_keys().await.unwrap(),
        KeyInit::AlreadyCorrect
    );
}

#[tokio::test]
async fn the_check_reveals_neither_the_sample_nor_the_keys() {
    let settings = new_database().await;
    let store = migrated(&settings).await;
    store.initialise_keys().await.unwrap();
    let rows = snapshot(&raw_pool(&settings).await).await;
    let (encrypted, hashed, _) = &rows[0];
    let contains = |haystack: &[u8], needle: &str| {
        haystack
            .windows(needle.len())
            .any(|w| w == needle.as_bytes())
    };
    assert!(
        !contains(encrypted, "xeb key check"),
        "the sample is stored in clear"
    );
    assert_eq!(hashed.len(), 32, "a SHA-256 keyed hash is 32 bytes");
    for secret in [common::ENCRYPTION_KEY, common::HASH_KEY] {
        assert!(!contains(encrypted, secret) && !contains(hashed, secret));
    }
}

#[tokio::test]
async fn a_wrong_encryption_key_is_refused_and_nothing_changes() {
    let settings = new_database().await;
    migrated(&settings).await.initialise_keys().await.unwrap();
    let pool = raw_pool(&settings).await;
    let before = snapshot(&pool).await;

    let wrong = Store::connect(&with_keys(&settings, OTHER_KEY, common::HASH_KEY))
        .await
        .unwrap();
    assert!(matches!(
        wrong.check_keys().await,
        Err(StoreError::KeyMismatch)
    ));
    assert!(matches!(
        wrong.require_keys().await,
        Err(StoreError::KeyMismatch)
    ));
    assert!(matches!(
        wrong.initialise_keys().await,
        Err(StoreError::KeyMismatch)
    ));
    assert_eq!(snapshot(&pool).await, before);
}

#[tokio::test]
async fn a_wrong_hash_key_is_refused_and_nothing_changes() {
    let settings = new_database().await;
    migrated(&settings).await.initialise_keys().await.unwrap();
    let pool = raw_pool(&settings).await;
    let before = snapshot(&pool).await;

    let wrong = Store::connect(&with_keys(&settings, common::ENCRYPTION_KEY, OTHER_KEY))
        .await
        .unwrap();
    assert!(matches!(
        wrong.check_keys().await,
        Err(StoreError::KeyMismatch)
    ));
    assert!(matches!(
        wrong.initialise_keys().await,
        Err(StoreError::KeyMismatch)
    ));
    assert_eq!(snapshot(&pool).await, before);
}

#[tokio::test]
async fn swapped_keys_are_refused() {
    let settings = new_database().await;
    migrated(&settings).await.initialise_keys().await.unwrap();
    let pool = raw_pool(&settings).await;
    let before = snapshot(&pool).await;

    let swapped = Store::connect(&with_keys(
        &settings,
        common::HASH_KEY,
        common::ENCRYPTION_KEY,
    ))
    .await
    .unwrap();
    assert!(matches!(
        swapped.check_keys().await,
        Err(StoreError::KeyMismatch)
    ));
    assert_eq!(snapshot(&pool).await, before);
}

#[tokio::test]
async fn a_missing_check_with_user_data_is_refused_and_nothing_is_written() {
    let settings = new_database().await;
    let store = migrated(&settings).await;
    let pool = raw_pool(&settings).await;
    // A real record, written without a key check (as if an earlier setup had lost it).
    store
        .create_verification(&NewVerification {
            user: UserId(21520579),
            group: GroupId(-1009999),
            challenge: "3f9a7c1e5b2d4086a1c7e9d3f5b82460",
            created_at: 1,
            expires_at: 2,
            muted: false,
            message_id: None,
            join_message_id: None,
        })
        .await
        .unwrap();

    assert!(matches!(
        store.initialise_keys().await,
        Err(StoreError::UserDataWithoutKeyCheck)
    ));
    assert!(matches!(
        store.require_keys().await,
        Err(StoreError::KeyCheckMissing)
    ));
    assert!(
        snapshot(&pool).await.is_empty(),
        "a check was written next to existing user data"
    );
}

#[tokio::test]
async fn empty_member_tables_do_not_block_writing_the_check() {
    let settings = new_database().await;
    // The member tables exist after migrating, but hold nothing yet.
    let store = migrated(&settings).await;
    assert_eq!(store.initialise_keys().await.unwrap(), KeyInit::Written);
}

#[tokio::test]
async fn text_round_trips_through_encryption_and_each_encryption_differs() {
    let settings = new_database().await;
    migrated(&settings).await;
    let pool = raw_pool(&settings).await;
    let text = "Привіт 🎉 Café Zürich señor";
    let encrypt = "SELECT pgp_sym_encrypt($1::text, $2::text, 'cipher-algo=aes256, s2k-mode=1')";
    let first: Vec<u8> = sqlx::query_scalar(encrypt)
        .bind(text)
        .bind(common::ENCRYPTION_KEY)
        .fetch_one(&pool)
        .await
        .unwrap();
    let second: Vec<u8> = sqlx::query_scalar(encrypt)
        .bind(text)
        .bind(common::ENCRYPTION_KEY)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_ne!(
        first, second,
        "the same text encrypted twice gave identical bytes"
    );
    let back: String = sqlx::query_scalar("SELECT pgp_sym_decrypt($1, $2::text)")
        .bind(&first)
        .bind(common::ENCRYPTION_KEY)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(back, text);
    // Lookup hashes, unlike ciphertext, are stable, so they can be indexed and compared.
    let hash = "SELECT hmac($1::text, $2::text, 'sha256')";
    let a: Vec<u8> = sqlx::query_scalar(hash)
        .bind("21520579")
        .bind(common::HASH_KEY)
        .fetch_one(&pool)
        .await
        .unwrap();
    let b: Vec<u8> = sqlx::query_scalar(hash)
        .bind("21520579")
        .bind(common::HASH_KEY)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(a, b);
}

#[tokio::test]
async fn ten_thousand_values_decrypt_in_reasonable_time() {
    let settings = new_database().await;
    migrated(&settings).await;
    let pool = raw_pool(&settings).await;
    sqlx::query("CREATE TABLE timing (value bytea)")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO timing SELECT pgp_sym_encrypt(g::text, $1::text, 'cipher-algo=aes256, s2k-mode=1') \
         FROM generate_series(1, 10000) g",
    )
    .bind(common::ENCRYPTION_KEY)
    .execute(&pool)
    .await
    .unwrap();

    let started = Instant::now();
    let total: i64 = sqlx::query_scalar(
        "SELECT sum(pgp_sym_decrypt(value, $1::text)::bigint)::bigint FROM timing",
    )
    .bind(common::ENCRYPTION_KEY)
    .fetch_one(&pool)
    .await
    .unwrap();
    let elapsed = started.elapsed();
    eprintln!("decrypting 10,000 values took {elapsed:?}");
    assert_eq!(total, 50_005_000);
    assert!(
        elapsed.as_secs() < 20,
        "decryption is too slow: {elapsed:?}"
    );
}
