//! Removals, clean-up entries and the ban list, against a real PostgreSQL.

mod common;

use common::{assert_none_in, dump_of_all_tables, migrated_store_and_settings, raw_pool};
use xeb::config::Settings;
use xeb::store::{CleanupEntry, GroupId, Removal, Store, UserId};

const ALICE: UserId = UserId(21520579);
const BOB: UserId = UserId(777_777_001);
const GROUP: GroupId = GroupId(-1009999);
const OTHER_GROUP: GroupId = GroupId(-1008888);
const NOW: i64 = 1_800_000_000;

async fn setup() -> (Store, Settings) {
    let (store, settings) = migrated_store_and_settings().await;
    store.initialise_keys().await.unwrap();
    (store, settings)
}

#[tokio::test]
async fn a_removal_is_recorded_with_its_cause_and_time() {
    let (store, _) = setup().await;
    store
        .record_removal(ALICE, GROUP, "ATTACKMODEON", NOW)
        .await
        .unwrap();
    let found = store.removals_for(ALICE, GROUP).await.unwrap();
    assert_eq!(
        found,
        [Removal {
            id: found[0].id,
            user: ALICE,
            group_id: GROUP,
            cause: "ATTACKMODEON".into(),
            occurred_at: NOW
        }]
    );
}

#[tokio::test]
async fn removals_are_listed_oldest_first_and_only_for_that_member_and_group() {
    let (store, _) = setup().await;
    store
        .record_removal(ALICE, GROUP, "KICKNOHANDLE", NOW)
        .await
        .unwrap();
    store
        .record_removal(ALICE, GROUP, "VERIFYEXPIRE", NOW + 10)
        .await
        .unwrap();
    store
        .record_removal(BOB, GROUP, "KICKNOICONS", NOW)
        .await
        .unwrap();
    store
        .record_removal(ALICE, OTHER_GROUP, "KICKSPAMPHRASE", NOW)
        .await
        .unwrap();

    let causes: Vec<String> = store
        .removals_for(ALICE, GROUP)
        .await
        .unwrap()
        .into_iter()
        .map(|r| r.cause)
        .collect();
    assert_eq!(causes, ["KICKNOHANDLE", "VERIFYEXPIRE"]);
    assert!(
        store
            .removals_for(UserId(1), GROUP)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn clean_up_entries_are_due_only_after_their_lifetime() {
    let (store, _) = setup().await;
    store.schedule_cleanup(GROUP, 1001, NOW, 30).await.unwrap();
    store.schedule_cleanup(GROUP, 1002, NOW, 120).await.unwrap();
    assert!(store.due_cleanups(NOW).await.unwrap().is_empty());
    assert!(
        store.due_cleanups(NOW + 30).await.unwrap().is_empty(),
        "due at exactly its lifetime, not after"
    );
    let due = store.due_cleanups(NOW + 31).await.unwrap();
    assert_eq!(due.iter().map(|e| e.message_id).collect::<Vec<_>>(), [1001]);
    let all = store.due_cleanups(NOW + 1000).await.unwrap();
    assert_eq!(
        all.iter().map(|e| e.message_id).collect::<Vec<_>>(),
        [1001, 1002]
    );
}

#[tokio::test]
async fn a_clean_up_entry_is_gone_once_deleted() {
    let (store, _) = setup().await;
    store.schedule_cleanup(GROUP, 1001, NOW, 30).await.unwrap();
    store
        .schedule_cleanup(OTHER_GROUP, 2001, NOW, 30)
        .await
        .unwrap();
    let due: Vec<CleanupEntry> = store.due_cleanups(NOW + 100).await.unwrap();
    assert_eq!(due.len(), 2);
    assert_eq!((due[0].group_id, due[0].message_id), (GROUP, 1001));
    assert!(store.delete_cleanup(due[0].id).await.unwrap());
    assert!(
        !store.delete_cleanup(due[0].id).await.unwrap(),
        "deleted twice"
    );
    let left = store.due_cleanups(NOW + 100).await.unwrap();
    assert_eq!(
        left.iter().map(|e| e.message_id).collect::<Vec<_>>(),
        [2001]
    );
}

#[tokio::test]
async fn a_negative_lifetime_is_refused() {
    let (store, _) = setup().await;
    assert!(store.schedule_cleanup(GROUP, 1001, NOW, -5).await.is_err());
}

#[tokio::test]
async fn the_ban_list_keeps_one_entry_per_member_with_its_reason() {
    let (store, _) = setup().await;
    assert!(store.blacklist_entry(ALICE).await.unwrap().is_none());
    assert!(
        store
            .blacklist_add(ALICE, "Спам 🚫 and café links", NOW)
            .await
            .unwrap()
    );
    assert!(
        !store
            .blacklist_add(ALICE, "a different reason", NOW + 5)
            .await
            .unwrap(),
        "listed twice"
    );

    let entry = store.blacklist_entry(ALICE).await.unwrap().unwrap();
    assert_eq!(
        (entry.user, entry.reason.as_str(), entry.added_at),
        (ALICE, "Спам 🚫 and café links", NOW)
    );
    assert!(store.blacklist_entry(BOB).await.unwrap().is_none());
}

#[tokio::test]
async fn a_member_can_be_taken_off_the_ban_list() {
    let (store, _) = setup().await;
    store.blacklist_add(ALICE, "reason", NOW).await.unwrap();
    assert!(store.blacklist_remove(ALICE).await.unwrap());
    assert!(!store.blacklist_remove(ALICE).await.unwrap());
    assert!(store.blacklist_entry(ALICE).await.unwrap().is_none());
    assert!(
        store.blacklist_add(ALICE, "again", NOW + 1).await.unwrap(),
        "could not be listed again"
    );
}

#[tokio::test]
async fn a_raw_dump_shows_no_user_id_and_no_ban_reason() {
    let (store, settings) = setup().await;
    let reason = "reason-text-that-must-stay-private-6a2f";
    store
        .record_removal(ALICE, GROUP, "VERIFYEXPIRE", NOW)
        .await
        .unwrap();
    store.schedule_cleanup(GROUP, 1001, NOW, 30).await.unwrap();
    store.blacklist_add(BOB, reason, NOW).await.unwrap();

    let dump = dump_of_all_tables(&raw_pool(&settings).await).await;
    assert_none_in(
        &dump,
        &[ALICE.0.to_string(), BOB.0.to_string(), reason.to_string()],
    );
}
