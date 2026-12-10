//! The cache of group settings.

mod common;

use common::{migrated_store_and_settings, raw_pool};
use sqlx::{Executor, PgPool};
use xeb::settings::Groups;
use xeb::store::{Flag, GroupId, NumberSetting, TextSetting};

const GROUP: GroupId = GroupId(-1009999);
const OTHER: GroupId = GroupId(-1008888);

async fn groups() -> (Groups, PgPool) {
    let (store, settings) = migrated_store_and_settings().await;
    let pool = raw_pool(&settings).await;
    (Groups::new(store), pool)
}

/// Changes a row without the cache knowing.
async fn change_behind_its_back(pool: &PgPool, language: &str) {
    sqlx::query("UPDATE configs SET language = $1")
        .bind(language)
        .execute(pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_new_group_gets_defaults_and_is_then_read_from_the_cache() {
    let (groups, pool) = groups().await;
    let first = groups.get(GROUP).await.unwrap();
    assert_eq!(first.language, "en");
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM configs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 1);
    change_behind_its_back(&pool, "de").await;
    assert_eq!(groups.get(GROUP).await.unwrap().language, "en");
    // Even with the table gone, a cached group is still served.
    pool.execute("ALTER TABLE configs RENAME TO configs_gone")
        .await
        .unwrap();
    assert_eq!(groups.get(GROUP).await.unwrap().language, "en");
}

#[tokio::test]
async fn invalidating_one_group_reads_it_again_and_leaves_the_others() {
    let (groups, pool) = groups().await;
    groups.get(GROUP).await.unwrap();
    groups.get(OTHER).await.unwrap();
    change_behind_its_back(&pool, "de").await;
    groups.invalidate(GROUP);
    assert_eq!(groups.get(GROUP).await.unwrap().language, "de");
    assert_eq!(groups.get(OTHER).await.unwrap().language, "en");
}

#[tokio::test]
async fn a_change_is_seen_at_once() {
    let (groups, _) = groups().await;
    groups.get(GROUP).await.unwrap();

    assert!(
        groups
            .set_flag(GROUP, Flag::AttackMode, true)
            .await
            .unwrap()
    );
    assert!(groups.get(GROUP).await.unwrap().attackmode);

    assert!(
        groups
            .set_text(GROUP, TextSetting::Language, "fr")
            .await
            .unwrap()
    );
    assert_eq!(groups.get(GROUP).await.unwrap().language, "fr");

    assert!(
        groups
            .set_number(GROUP, NumberSetting::VerifyDelay, 7)
            .await
            .unwrap()
    );
    assert_eq!(groups.get(GROUP).await.unwrap().verifydelay, 7);

    assert!(groups.set_max_attempts(GROUP, Some(3)).await.unwrap());
    assert_eq!(groups.get(GROUP).await.unwrap().max_attempts, Some(3));
}

#[tokio::test]
async fn a_change_that_fails_is_not_believed() {
    let (groups, pool) = groups().await;
    groups.get(GROUP).await.unwrap();
    pool.execute(
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS \
         $$ BEGIN RAISE EXCEPTION 'test refusal'; END $$; \
         CREATE TRIGGER refuse BEFORE UPDATE ON configs FOR EACH ROW EXECUTE FUNCTION refuse();",
    )
    .await
    .unwrap();
    assert!(
        groups
            .set_flag(GROUP, Flag::AttackMode, true)
            .await
            .is_err()
    );
    assert!(!groups.get(GROUP).await.unwrap().attackmode);
}

#[tokio::test]
async fn settings_that_cannot_be_read_are_an_error_and_nothing_is_guessed_or_kept() {
    let (groups, pool) = groups().await;
    pool.execute("ALTER TABLE configs ADD COLUMN test_required integer NOT NULL")
        .await
        .unwrap();
    assert!(groups.get(GROUP).await.is_err());
    pool.execute("ALTER TABLE configs DROP COLUMN test_required")
        .await
        .unwrap();
    change_behind_its_back(&pool, "de").await;
    assert_eq!(groups.get(GROUP).await.unwrap().group_id, GROUP);
}

#[tokio::test]
async fn a_read_overtaken_by_an_invalidation_is_not_kept() {
    let (groups, pool) = groups().await;
    // Hold the table, so the read is certainly still going when the invalidation happens.
    let mut lock = pool.begin().await.unwrap();
    lock.execute("LOCK TABLE configs IN ACCESS EXCLUSIVE MODE")
        .await
        .unwrap();
    let reading = tokio::spawn({
        let groups = groups.clone();
        async move { groups.get(GROUP).await.unwrap() }
    });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(!reading.is_finished());
    groups.invalidate(GROUP);
    lock.commit().await.unwrap();
    reading.await.unwrap();
    change_behind_its_back(&pool, "de").await;
    assert_eq!(groups.get(GROUP).await.unwrap().language, "de");
}
