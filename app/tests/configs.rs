//! Group settings against a real PostgreSQL.

mod common;

use common::{migrated_store, new_database, raw_pool};
use xeb::store::{Flag, GroupId, GroupSettings, NumberSetting, Store, TextSetting};

const GROUP: GroupId = GroupId(-1009999);

fn defaults() -> GroupSettings {
    GroupSettings {
        group_id: GROUP,
        language: "en".into(),
        attackmode: false,
        phraseban: false,
        kicknohandle: false,
        kicknoicons: false,
        kickblacklisted: false,
        kickunverifiedmedia: false,
        verifyannounce: true,
        verifymute: false,
        verifydelay: 30,
        verifyask: String::new(),
        verifymessage: String::new(),
        mediadelay: false,
        mediadelaytime: 30,
        dontdeletejoinmessage: false,
        max_attempts: None,
    }
}

fn flag_value(settings: &GroupSettings, flag: Flag) -> bool {
    match flag {
        Flag::AttackMode => settings.attackmode,
        Flag::PhraseBan => settings.phraseban,
        Flag::KickNoHandle => settings.kicknohandle,
        Flag::KickNoIcons => settings.kicknoicons,
        Flag::KickBlacklisted => settings.kickblacklisted,
        Flag::KickUnverifiedMedia => settings.kickunverifiedmedia,
        Flag::VerifyAnnounce => settings.verifyannounce,
        Flag::VerifyMute => settings.verifymute,
        Flag::MediaDelay => settings.mediadelay,
        Flag::DontDeleteJoinMessage => settings.dontdeletejoinmessage,
    }
}

#[tokio::test]
async fn migrating_twice_changes_nothing() {
    let settings = new_database().await;
    let store = Store::connect(&settings).await.unwrap();
    assert_eq!(store.migrate().await.unwrap(), 1);

    let pool = raw_pool(&settings).await;
    let record =
        "SELECT version, checksum, installed_on::text FROM _sqlx_migrations ORDER BY version";
    let first: Vec<(i64, Vec<u8>, String)> = sqlx::query_as(record).fetch_all(&pool).await.unwrap();
    assert_eq!(store.migrate().await.unwrap(), 1);
    let second: Vec<(i64, Vec<u8>, String)> =
        sqlx::query_as(record).fetch_all(&pool).await.unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(first, second, "a second run changed the migration record");
}

#[tokio::test]
async fn a_group_without_settings_has_none() {
    let store = migrated_store().await;
    assert_eq!(store.group_settings(GROUP).await.unwrap(), None);
}

#[tokio::test]
async fn a_new_group_gets_todays_defaults() {
    let store = migrated_store().await;
    assert_eq!(
        store.group_settings_or_default(GROUP).await.unwrap(),
        defaults()
    );
    assert_eq!(store.group_settings(GROUP).await.unwrap(), Some(defaults()));
}

#[tokio::test]
async fn asking_again_keeps_the_changes() {
    let store = migrated_store().await;
    store.group_settings_or_default(GROUP).await.unwrap();
    assert!(store.set_flag(GROUP, Flag::PhraseBan, true).await.unwrap());
    let again = store.group_settings_or_default(GROUP).await.unwrap();
    assert!(again.phraseban);
}

#[tokio::test]
async fn every_flag_can_be_switched_both_ways() {
    let store = migrated_store().await;
    store.group_settings_or_default(GROUP).await.unwrap();
    for &flag in Flag::ALL {
        for on in [true, false] {
            assert!(store.set_flag(GROUP, flag, on).await.unwrap());
            let read = store.group_settings(GROUP).await.unwrap().unwrap();
            assert_eq!(flag_value(&read, flag), on, "{flag:?} {on}");
        }
    }
}

#[tokio::test]
async fn one_flag_leaves_the_others_alone() {
    let store = migrated_store().await;
    store.group_settings_or_default(GROUP).await.unwrap();
    store
        .set_flag(GROUP, Flag::KickNoIcons, true)
        .await
        .unwrap();
    let mut expected = defaults();
    expected.kicknoicons = true;
    assert_eq!(store.group_settings(GROUP).await.unwrap(), Some(expected));
}

#[tokio::test]
async fn numbers_and_the_attempt_limit_can_be_changed() {
    let store = migrated_store().await;
    store.group_settings_or_default(GROUP).await.unwrap();
    store
        .set_number(GROUP, NumberSetting::VerifyDelay, 45)
        .await
        .unwrap();
    store
        .set_number(GROUP, NumberSetting::MediaDelayTime, 7)
        .await
        .unwrap();
    store.set_max_attempts(GROUP, Some(3)).await.unwrap();
    let read = store.group_settings(GROUP).await.unwrap().unwrap();
    assert_eq!(
        (read.verifydelay, read.mediadelaytime, read.max_attempts),
        (45, 7, Some(3))
    );
    store.set_max_attempts(GROUP, None).await.unwrap();
    assert_eq!(
        store
            .group_settings(GROUP)
            .await
            .unwrap()
            .unwrap()
            .max_attempts,
        None
    );
}

#[tokio::test]
async fn impossible_numbers_are_refused() {
    let store = migrated_store().await;
    store.group_settings_or_default(GROUP).await.unwrap();
    assert!(
        store
            .set_number(GROUP, NumberSetting::VerifyDelay, -5)
            .await
            .is_err()
    );
    assert!(
        store
            .set_number(GROUP, NumberSetting::MediaDelayTime, -1)
            .await
            .is_err()
    );
    assert!(store.set_max_attempts(GROUP, Some(0)).await.is_err());
    assert_eq!(store.group_settings(GROUP).await.unwrap(), Some(defaults()));
}

#[tokio::test]
async fn cyrillic_emoji_and_accents_read_back_unchanged() {
    let store = migrated_store().await;
    store.group_settings_or_default(GROUP).await.unwrap();
    let text = "Привіт, %NAME! Café Zürich, señor 🎉👍 %ACTURL";
    store
        .set_text(GROUP, TextSetting::VerifyAsk, text)
        .await
        .unwrap();
    store
        .set_text(GROUP, TextSetting::VerifyMessage, "Ласкаво просимо 🙂")
        .await
        .unwrap();
    store
        .set_text(GROUP, TextSetting::Language, "uk")
        .await
        .unwrap();
    let read = store.group_settings(GROUP).await.unwrap().unwrap();
    assert_eq!(read.verifyask, text);
    assert_eq!(read.verifymessage, "Ласкаво просимо 🙂");
    assert_eq!(read.language, "uk");
}

#[tokio::test]
async fn changing_a_group_without_settings_reports_that() {
    let store = migrated_store().await;
    assert!(!store.set_flag(GROUP, Flag::AttackMode, true).await.unwrap());
    assert!(
        !store
            .set_text(GROUP, TextSetting::Language, "de")
            .await
            .unwrap()
    );
    assert!(
        !store
            .set_number(GROUP, NumberSetting::VerifyDelay, 5)
            .await
            .unwrap()
    );
    assert_eq!(store.group_settings(GROUP).await.unwrap(), None);
}

#[tokio::test]
async fn groups_do_not_share_settings() {
    let store = migrated_store().await;
    let other = GroupId(-42);
    store.group_settings_or_default(GROUP).await.unwrap();
    store.group_settings_or_default(other).await.unwrap();
    store.set_flag(GROUP, Flag::AttackMode, true).await.unwrap();
    assert!(
        !store
            .group_settings(other)
            .await
            .unwrap()
            .unwrap()
            .attackmode
    );
}
