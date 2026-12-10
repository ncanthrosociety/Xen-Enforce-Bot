//! Verification records and failure counts, against a real PostgreSQL.

mod common;

use std::time::Instant;

use common::{ENCRYPTION_KEY, HASH_KEY, migrated_store_and_settings, raw_pool};
use xeb::config::Settings;
use xeb::store::{GroupId, NewVerification, Store, UserId, Verification};

const ALICE: UserId = UserId(21520579);
const BOB: UserId = UserId(777_777_001);
const GROUP: GroupId = GroupId(-1009999);
const OTHER_GROUP: GroupId = GroupId(-1008888);
const CHALLENGE: &str = "3f9a7c1e5b2d4086a1c7e9d3f5b82460";
const NOW: i64 = 1_800_000_000;

fn new(user: UserId, group: GroupId, challenge: &str) -> NewVerification<'_> {
    NewVerification {
        user,
        group,
        challenge,
        created_at: NOW,
        expires_at: NOW + 1800,
        muted: false,
        message_id: Some(1001),
        join_message_id: Some(1000),
    }
}

async fn setup() -> (Store, Settings) {
    let (store, settings) = migrated_store_and_settings().await;
    store.initialise_keys().await.unwrap();
    (store, settings)
}

async fn store() -> Store {
    setup().await.0
}

#[tokio::test]
async fn a_new_record_is_found_by_member_with_its_fields() {
    let store = store().await;
    let id = store
        .create_verification(&new(ALICE, GROUP, CHALLENGE))
        .await
        .unwrap();
    let found = store
        .latest_verification(ALICE, GROUP)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        found,
        Verification {
            id,
            user: ALICE,
            group_id: GROUP,
            created_at: NOW,
            expires_at: NOW + 1800,
            verified_at: None,
            verified: false,
            notified: false,
            trusted: false,
            muted: false,
            message_id: Some(1001),
            join_message_id: Some(1000),
        }
    );
}

#[tokio::test]
async fn the_muted_flag_and_missing_message_ids_are_stored() {
    let store = store().await;
    let mut record = new(ALICE, GROUP, CHALLENGE);
    record.muted = true;
    record.message_id = None;
    record.join_message_id = None;
    let id = store.create_verification(&record).await.unwrap();
    let found = store
        .latest_verification(ALICE, GROUP)
        .await
        .unwrap()
        .unwrap();
    assert!(found.muted && found.message_id.is_none() && found.join_message_id.is_none());
    assert!(store.set_muted(id, false).await.unwrap());
    assert!(
        !store
            .latest_verification(ALICE, GROUP)
            .await
            .unwrap()
            .unwrap()
            .muted
    );
}

#[tokio::test]
async fn a_record_is_found_by_its_link_id() {
    let store = store().await;
    let id = store
        .create_verification(&new(ALICE, GROUP, CHALLENGE))
        .await
        .unwrap();
    let found = store
        .verification_by_challenge(CHALLENGE)
        .await
        .unwrap()
        .unwrap();
    assert_eq!((found.id, found.user, found.group_id), (id, ALICE, GROUP));
    assert!(
        store
            .verification_by_challenge("not-a-real-link-id")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn unknown_members_and_other_groups_have_no_record() {
    let store = store().await;
    store
        .create_verification(&new(ALICE, GROUP, CHALLENGE))
        .await
        .unwrap();
    assert!(
        store
            .latest_verification(BOB, GROUP)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        store
            .latest_verification(ALICE, OTHER_GROUP)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn rejoining_replaces_the_earlier_record() {
    let store = store().await;
    store
        .create_verification(&new(ALICE, GROUP, CHALLENGE))
        .await
        .unwrap();
    let second = store
        .create_verification(&new(ALICE, GROUP, "second-link-id-0000000000000000"))
        .await
        .unwrap();
    assert!(
        store
            .verification_by_challenge(CHALLENGE)
            .await
            .unwrap()
            .is_none(),
        "the old link still works"
    );
    assert_eq!(
        store
            .latest_verification(ALICE, GROUP)
            .await
            .unwrap()
            .unwrap()
            .id,
        second
    );
    assert_eq!(store.unfinished_verifications().await.unwrap().len(), 1);
}

#[tokio::test]
async fn records_of_other_members_and_groups_are_not_replaced() {
    let store = store().await;
    store
        .create_verification(&new(ALICE, GROUP, "link-alice-group-00000000000000000"))
        .await
        .unwrap();
    store
        .create_verification(&new(BOB, GROUP, "link-bob-group-0000000000000000000"))
        .await
        .unwrap();
    store
        .create_verification(&new(
            ALICE,
            OTHER_GROUP,
            "link-alice-other-00000000000000000",
        ))
        .await
        .unwrap();
    store
        .create_verification(&new(ALICE, GROUP, "link-alice-group-again-000000000"))
        .await
        .unwrap();
    assert_eq!(store.unfinished_verifications().await.unwrap().len(), 3);
}

#[tokio::test]
async fn verifying_by_link_sets_the_time_and_a_second_submit_does_not_move_it() {
    let store = store().await;
    store
        .create_verification(&new(ALICE, GROUP, CHALLENGE))
        .await
        .unwrap();
    assert!(store.mark_verified(CHALLENGE, NOW + 60).await.unwrap());
    let first = store
        .verification_by_challenge(CHALLENGE)
        .await
        .unwrap()
        .unwrap();
    assert!(first.verified && !first.trusted);
    assert_eq!(first.verified_at, Some(NOW + 60));

    assert!(
        !store.mark_verified(CHALLENGE, NOW + 9999).await.unwrap(),
        "a second submit changed the record"
    );
    let second = store
        .verification_by_challenge(CHALLENGE)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second.verified_at, Some(NOW + 60));
    assert!(
        !store
            .mark_verified("not-a-real-link-id", NOW)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn an_administrator_can_verify_and_trust_a_member() {
    let store = store().await;
    store
        .create_verification(&new(ALICE, GROUP, CHALLENGE))
        .await
        .unwrap();
    assert!(store.verify_member(ALICE, GROUP, NOW + 5).await.unwrap());
    let found = store
        .latest_verification(ALICE, GROUP)
        .await
        .unwrap()
        .unwrap();
    assert!(found.verified && found.trusted);
    assert_eq!(found.verified_at, Some(NOW + 5));
    assert!(
        !store.verify_member(BOB, GROUP, NOW).await.unwrap(),
        "verified a member with no record"
    );
}

#[tokio::test]
async fn unfinished_lists_waiting_and_unannounced_records_only() {
    let store = store().await;
    let waiting = store
        .create_verification(&new(ALICE, GROUP, "link-waiting-0000000000000000000"))
        .await
        .unwrap();
    let done = store
        .create_verification(&new(BOB, GROUP, "link-done-000000000000000000000"))
        .await
        .unwrap();
    store
        .mark_verified("link-done-000000000000000000000", NOW)
        .await
        .unwrap();

    let ids: Vec<i64> = store
        .unfinished_verifications()
        .await
        .unwrap()
        .iter()
        .map(|v| v.id)
        .collect();
    assert_eq!(
        ids,
        [waiting, done],
        "a verified record not yet announced still needs attention"
    );
    assert!(store.claim_success(done).await.unwrap());
    let ids: Vec<i64> = store
        .unfinished_verifications()
        .await
        .unwrap()
        .iter()
        .map(|v| v.id)
        .collect();
    assert_eq!(ids, [waiting]);
}

#[tokio::test]
async fn only_records_with_something_to_do_are_due_and_success_is_claimed_once() {
    let store = store().await;
    let waiting = store
        .create_verification(&new(ALICE, GROUP, "link-waiting-0000000000000000000"))
        .await
        .unwrap();
    let done = store
        .create_verification(&new(BOB, GROUP, "link-done-000000000000000000000"))
        .await
        .unwrap();
    let expires = store
        .verification(waiting)
        .await
        .unwrap()
        .unwrap()
        .expires_at;
    assert!(store.due_verifications(expires).await.unwrap().is_empty());
    assert_eq!(
        store.due_verifications(expires + 1).await.unwrap(),
        [(waiting, GROUP), (done, GROUP)]
    );
    assert!(
        !store.claim_success(done).await.unwrap(),
        "not verified yet"
    );

    store.add_failure(BOB, GROUP).await.unwrap();
    store.add_failure(BOB, OTHER_GROUP).await.unwrap();
    store
        .mark_verified("link-done-000000000000000000000", NOW)
        .await
        .unwrap();
    assert_eq!(
        store.due_verifications(expires).await.unwrap(),
        [(done, GROUP)]
    );
    assert_eq!(store.failures(BOB, GROUP).await.unwrap(), 1);
    assert!(store.claim_success(done).await.unwrap());
    assert!(!store.claim_success(done).await.unwrap());
    assert_eq!(store.failures(BOB, GROUP).await.unwrap(), 0);
    assert_eq!(store.failures(BOB, OTHER_GROUP).await.unwrap(), 1);
    assert!(store.due_verifications(expires).await.unwrap().is_empty());
    assert!(store.verification(done).await.unwrap().unwrap().notified);
}

#[tokio::test]
async fn expiry_is_judged_from_the_time_and_the_verified_flag() {
    let store = store().await;
    store
        .create_verification(&new(ALICE, GROUP, CHALLENGE))
        .await
        .unwrap();
    let record = store
        .latest_verification(ALICE, GROUP)
        .await
        .unwrap()
        .unwrap();
    assert!(!record.is_expired(NOW + 1800));
    assert!(record.is_expired(NOW + 1801));
    store.mark_verified(CHALLENGE, NOW).await.unwrap();
    let verified = store
        .latest_verification(ALICE, GROUP)
        .await
        .unwrap()
        .unwrap();
    assert!(
        !verified.is_expired(NOW + 999_999),
        "a verified member cannot expire"
    );
}

#[tokio::test]
async fn a_record_can_be_removed() {
    let store = store().await;
    let id = store
        .create_verification(&new(ALICE, GROUP, CHALLENGE))
        .await
        .unwrap();
    assert!(store.remove_verification(id).await.unwrap());
    assert!(!store.remove_verification(id).await.unwrap());
    assert!(
        store
            .latest_verification(ALICE, GROUP)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn failures_are_counted_per_member_and_group_and_can_be_reset() {
    let store = store().await;
    assert_eq!(store.failures(ALICE, GROUP).await.unwrap(), 0);
    assert_eq!(store.add_failure(ALICE, GROUP).await.unwrap(), 1);
    assert_eq!(store.add_failure(ALICE, GROUP).await.unwrap(), 2);
    assert_eq!(store.add_failure(BOB, GROUP).await.unwrap(), 1);
    assert_eq!(store.add_failure(ALICE, OTHER_GROUP).await.unwrap(), 1);
    assert_eq!(store.failures(ALICE, GROUP).await.unwrap(), 2);

    store.reset_failures(ALICE, GROUP).await.unwrap();
    assert_eq!(store.failures(ALICE, GROUP).await.unwrap(), 0);
    assert_eq!(
        store.failures(BOB, GROUP).await.unwrap(),
        1,
        "another member's count changed"
    );
    assert_eq!(
        store.failures(ALICE, OTHER_GROUP).await.unwrap(),
        1,
        "another group's count changed"
    );
    assert_eq!(
        store.add_failure(ALICE, GROUP).await.unwrap(),
        1,
        "counting did not start again from one"
    );
}

#[tokio::test]
async fn a_raw_dump_of_every_table_shows_no_user_id_and_no_link_id() {
    let (store, settings) = setup().await;
    store
        .create_verification(&new(ALICE, GROUP, CHALLENGE))
        .await
        .unwrap();
    store.mark_verified(CHALLENGE, NOW).await.unwrap();
    store.add_failure(ALICE, GROUP).await.unwrap();
    store.add_failure(BOB, GROUP).await.unwrap();

    let dump = common::dump_of_all_tables(&raw_pool(&settings).await).await;
    common::assert_none_in(
        &dump,
        &[
            ALICE.0.to_string(),
            BOB.0.to_string(),
            CHALLENGE.to_string(),
            ENCRYPTION_KEY.to_string(),
            HASH_KEY.to_string(),
        ],
    );
}

#[tokio::test]
async fn ten_thousand_pending_records_can_be_read_quickly() {
    let (store, settings) = setup().await;
    let pool = raw_pool(&settings).await;
    sqlx::query(
        "INSERT INTO verify (user_hash, user_enc, group_id, challenge_hash, created_at, expires_at) \
         SELECT hmac(g::text, $2::text, 'sha256'), \
                pgp_sym_encrypt(g::text, $1::text, 'cipher-algo=aes256, s2k-mode=1'), \
                -1009999, hmac('link' || g::text, $2::text, 'sha256'), 1, 2 \
         FROM generate_series(1, 10000) g",
    )
    .bind(ENCRYPTION_KEY)
    .bind(HASH_KEY)
    .execute(&pool)
    .await
    .unwrap();

    let started = Instant::now();
    let records = store.unfinished_verifications().await.unwrap();
    let elapsed = started.elapsed();
    eprintln!("reading 10,000 pending records took {elapsed:?}");
    assert_eq!(records.len(), 10_000);
    assert_eq!(
        records.iter().map(|r| r.user.0).sum::<i64>(),
        50_005_000,
        "member IDs were not decrypted correctly"
    );
    assert!(elapsed.as_secs() < 20, "reading is too slow: {elapsed:?}");

    // A single member is still found through the index, not by decrypting everything.
    let started = Instant::now();
    let found = store
        .latest_verification(UserId(7777), GROUP)
        .await
        .unwrap()
        .unwrap();
    eprintln!(
        "finding one member among 10,000 took {:?}",
        started.elapsed()
    );
    assert_eq!(found.user, UserId(7777));
}

#[tokio::test]
async fn the_verified_state_of_a_link_can_be_read_without_the_member() {
    let store = store().await;
    assert_eq!(store.challenge_verified(CHALLENGE).await.unwrap(), None);
    store
        .create_verification(&new(ALICE, GROUP, CHALLENGE))
        .await
        .unwrap();
    assert_eq!(
        store.challenge_verified(CHALLENGE).await.unwrap(),
        Some(false)
    );
    assert_eq!(
        store.challenge_verified("another-link").await.unwrap(),
        None
    );
    store.mark_verified(CHALLENGE, NOW).await.unwrap();
    assert_eq!(
        store.challenge_verified(CHALLENGE).await.unwrap(),
        Some(true)
    );
}

#[tokio::test]
async fn a_link_with_a_nul_byte_is_not_found_rather_than_an_error() {
    let store = store().await;
    store
        .create_verification(&new(ALICE, GROUP, CHALLENGE))
        .await
        .unwrap();
    let nul = "abc\0def";
    assert_eq!(store.challenge_verified(nul).await.unwrap(), None);
    assert!(
        store
            .verification_by_challenge(nul)
            .await
            .unwrap()
            .is_none()
    );
    assert!(!store.mark_verified(nul, NOW).await.unwrap());
}
