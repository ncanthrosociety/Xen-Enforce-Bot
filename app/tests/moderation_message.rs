//! What happens to a person's messages in a group with filters on. Telegram is a fake that can
//! refuse; the database is real.

mod common;

use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::Router as Web;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::Uri;
use common::{migrated_store_and_settings, raw_pool};
use serde_json::{Value, json};
use sqlx::Executor;
use tokio::net::TcpListener;
use xeb::bot::{Handler, Hooks, Incoming, Router, Services};
use xeb::config::Settings;
use xeb::crypto::Secret;
use xeb::moderation::Phrases;
use xeb::settings::Groups;
use xeb::store::{Flag, GroupId, NewVerification, NumberSetting, UserId};
use xeb::telegram::{Client, Message};

const GROUP: GroupId = GroupId(-1009999);
const ALICE: i64 = 21520579;
const POSTED: i64 = 55;
const DELETED: &str = "deleteMessage 55";

#[derive(Default)]
struct Telegram {
    calls: Vec<String>,
    refuse: Vec<&'static str>,
}

type Shared = Arc<Mutex<Telegram>>;

async fn answer(State(telegram): State<Shared>, uri: Uri, body: Bytes) -> String {
    let field = |name: &str| {
        form_urlencoded::parse(&body)
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.into_owned())
            .unwrap_or_default()
    };
    let method = uri.path().rsplit('/').next().unwrap().to_string();
    let detail = match method.as_str() {
        "sendMessage" => field("text"),
        "deleteMessage" => field("message_id"),
        "banChatMember" if field("until_date").is_empty() => "for good".into(),
        "banChatMember" => {
            let until: u64 = field("until_date").parse().unwrap();
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
            // To the nearest ten seconds.
            format!("{}", (until - now.as_secs() + 5) / 10 * 10)
        }
        _ => String::new(),
    };
    let mut telegram = telegram.lock().unwrap();
    telegram.calls.push(format!("{method} {detail}"));
    if telegram.refuse.contains(&method.as_str()) {
        return json!({"ok": false, "error_code": 400, "description": "no"}).to_string();
    }
    let result = match method.as_str() {
        "sendMessage" => json!({"message_id": 900, "chat": {"id": GROUP.0}}),
        _ => json!(true),
    };
    json!({"ok": true, "result": result}).to_string()
}

struct Bot {
    router: Router,
    services: Services,
    settings: Settings,
    telegram: Shared,
}

fn now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    i64::try_from(since.as_secs()).unwrap()
}

impl Bot {
    async fn new(on: &[Flag]) -> Bot {
        let telegram = Shared::default();
        let app = Web::new().fallback(answer).with_state(telegram.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        let (store, settings) = migrated_store_and_settings().await;
        let services = Services {
            client: Client::new(Some(&base), Secret::new("1:t")).unwrap(),
            groups: Groups::new(store.clone()),
            store,
        };
        services.groups.get(GROUP).await.unwrap();
        for flag in on {
            services.groups.set_flag(GROUP, *flag, true).await.unwrap();
        }
        let me = serde_json::from_value(json!({"id": 1, "is_bot": true, "username": "TestBot"}))
            .unwrap();
        let mut hooks = Hooks::default();
        xeb::moderation::add(
            &mut hooks,
            Phrases::from_lines("zebra-quartz invented phrase"),
        );
        Bot {
            router: Router::new(hooks, services.clone(), me),
            services,
            settings,
            telegram,
        }
    }

    /// Alice has a record and has not verified.
    async fn challenged(&self) {
        self.services
            .store
            .create_verification(&NewVerification {
                user: UserId(ALICE),
                group: GROUP,
                challenge: "link-000000000000000000000000000",
                created_at: now(),
                expires_at: now() + 3600,
                muted: false,
                message_id: Some(10),
                join_message_id: Some(11),
            })
            .await
            .unwrap();
    }

    async fn verified(&self, seconds_ago: i64) {
        self.challenged().await;
        let store = &self.services.store;
        let link = "link-000000000000000000000000000";
        assert!(
            store
                .mark_verified(link, now() - seconds_ago)
                .await
                .unwrap()
        );
    }

    /// Alice posts a message with these fields; returns what Telegram was asked.
    async fn post(&self, content: Value) -> Vec<String> {
        let mut message = json!({
            "message_id": POSTED, "chat": {"id": GROUP.0},
            "from": {"id": ALICE, "first_name": "Alice"}
        });
        for (name, value) in content.as_object().unwrap() {
            message[name] = value.clone();
        }
        let message: Message = serde_json::from_value(message).unwrap();
        let settings = self.services.groups.get(GROUP).await.unwrap();
        self.router
            .handle(Incoming {
                update_id: 1,
                message,
                settings,
            })
            .await;
        std::mem::take(&mut self.telegram.lock().unwrap().calls)
    }

    async fn causes(&self) -> Vec<String> {
        let store = &self.services.store;
        let removals = store.removals_for(UserId(ALICE), GROUP).await.unwrap();
        removals.into_iter().map(|r| r.cause).collect()
    }
}

fn text(text: &str) -> Value {
    json!({"text": text})
}

/// A message in which Telegram marked a link.
fn link() -> Value {
    json!({"text": "x.example", "entities": [{"type": "url", "offset": 0, "length": 9}]})
}

fn media() -> [Value; 8] {
    let file = json!({"file_id": "f"});
    [
        json!({"photo": [file]}),
        json!({"video": file}),
        json!({"video_note": file}),
        json!({"document": file}),
        json!({"animation": file}),
        json!({"audio": file}),
        json!({"voice": file}),
        json!({"story": {"id": 1}}),
    ]
}

const FILTERS: [Flag; 3] = [
    Flag::VerifyMute,
    Flag::KickUnverifiedMedia,
    Flag::MediaDelay,
];

#[tokio::test]
async fn members_with_no_record_and_join_messages_are_left_alone() {
    let bot = Bot::new(&FILTERS).await;
    for content in [link(), media()[0].clone()] {
        assert!(bot.post(content).await.is_empty());
    }
    bot.challenged().await;
    let joined = json!({"new_chat_members": [{"id": 5, "is_bot": true, "first_name": "B"}]});
    assert!(bot.post(joined).await.is_empty());
}

#[tokio::test]
async fn the_mute_deletes_what_an_unverified_member_writes_and_nothing_else() {
    let bot = Bot::new(&[Flag::VerifyMute]).await;
    bot.challenged().await;
    assert_eq!(bot.post(text("hello")).await, [DELETED]);
    assert!(bot.post(media()[0].clone()).await.is_empty());
    bot.verified(0).await;
    assert!(bot.post(text("hello")).await.is_empty());
}

#[tokio::test]
async fn with_nothing_switched_on_nothing_happens() {
    let bot = Bot::new(&[]).await;
    bot.challenged().await;
    assert!(bot.post(link()).await.is_empty());
    assert!(bot.post(media()[0].clone()).await.is_empty());
}

#[tokio::test]
async fn an_unverified_member_posting_a_link_or_media_is_removed() {
    let captioned = json!({"video": {"file_id": "f"},
        "caption_entities": [{"type": "text_link", "offset": 0, "length": 1}]});
    for content in [link(), captioned].into_iter().chain(media()) {
        let bot = Bot::new(&[Flag::KickUnverifiedMedia, Flag::MediaDelay]).await;
        bot.challenged().await;
        assert_eq!(
            bot.post(content).await,
            [
                "banChatMember 500",
                "sendMessage Alice was removed from the chat for posting media before they \
                 verified.",
                DELETED,
            ]
        );
        assert_eq!(bot.causes().await, ["KICKURLUNACTIVATED"]);
    }
}

#[tokio::test]
async fn plain_text_stickers_and_verified_members_are_not_early_media() {
    let bot = Bot::new(&[Flag::KickUnverifiedMedia]).await;
    bot.challenged().await;
    assert!(bot.post(text("welcome")).await.is_empty());
    assert!(bot.post(text("see x.com")).await.is_empty());
    assert!(
        bot.post(json!({"sticker": {"file_id": "s"}}))
            .await
            .is_empty()
    );
    bot.verified(0).await;
    assert!(bot.post(media()[0].clone()).await.is_empty());
}

#[tokio::test]
async fn a_refused_ban_still_deletes_the_message_and_claims_nothing() {
    let bot = Bot::new(&[Flag::KickUnverifiedMedia]).await;
    bot.challenged().await;
    bot.telegram.lock().unwrap().refuse = vec!["banChatMember"];
    assert_eq!(
        bot.post(media()[0].clone()).await,
        ["banChatMember 500", DELETED]
    );
    assert!(bot.causes().await.is_empty());
}

#[tokio::test]
async fn the_delay_warns_an_unverified_member_about_anything() {
    let bot = Bot::new(&[Flag::MediaDelay]).await;
    bot.challenged().await;
    assert_eq!(
        bot.post(text("hello")).await,
        [
            "sendMessage Alice, you must verify before you can post media.",
            DELETED
        ]
    );
}

#[tokio::test]
async fn the_delay_holds_links_and_media_back_until_its_hours_are_up() {
    let bot = Bot::new(&[Flag::MediaDelay, Flag::KickUnverifiedMedia]).await;
    let groups = &bot.services.groups;
    groups
        .set_number(GROUP, NumberSetting::MediaDelayTime, 2)
        .await
        .unwrap();
    bot.verified(2 * 3600 - 60).await;
    for content in media().into_iter().chain([link()]) {
        assert_eq!(
            bot.post(content).await,
            [
                "sendMessage Alice, you must wait 2 hours to post media after you've verified.",
                DELETED
            ]
        );
    }
    assert!(bot.post(text("hello")).await.is_empty());
    assert!(
        bot.post(json!({"sticker": {"file_id": "s"}}))
            .await
            .is_empty()
    );
    bot.verified(2 * 3600 + 60).await;
    assert!(bot.post(media()[0].clone()).await.is_empty());
    assert!(bot.post(link()).await.is_empty());
}

#[tokio::test]
async fn the_delay_does_not_apply_to_a_member_an_admin_vouched_for() {
    let bot = Bot::new(&[Flag::MediaDelay]).await;
    bot.challenged().await;
    let store = &bot.services.store;
    assert!(
        store
            .verify_member(UserId(ALICE), GROUP, now())
            .await
            .unwrap()
    );
    assert!(bot.post(media()[0].clone()).await.is_empty());
}

#[tokio::test]
async fn a_record_that_cannot_be_read_gets_nobody_removed_or_deleted() {
    let bot = Bot::new(&FILTERS).await;
    bot.challenged().await;
    let pool = raw_pool(&bot.settings).await;
    pool.execute("ALTER TABLE verify RENAME TO verify_gone")
        .await
        .unwrap();
    assert!(bot.post(link()).await.is_empty());
}

const BLOCKED: &str = "Buy my ZEBRA-QUARTZ Invented Phrase now http://x";
const BANNED: &str = "sendMessage Permanently banned the member with ID 21520579 for posting a \
                      blocked phrase. Admins: if this was a mistake, please report it to \
                      contact@ncanthrosociety.com.";

#[tokio::test]
async fn a_blocked_phrase_bans_for_good_before_the_other_filters() {
    // With a record that has not verified, and with none.
    for challenged in [true, false] {
        let bot = Bot::new(&[Flag::PhraseBan, Flag::KickUnverifiedMedia, Flag::MediaDelay]).await;
        if challenged {
            bot.challenged().await;
        }
        assert_eq!(
            bot.post(text(BLOCKED)).await,
            ["banChatMember for good", BANNED, DELETED]
        );
        assert_eq!(bot.causes().await, ["KICKSPAMPHRASE"]);
    }
}

#[tokio::test]
async fn other_text_or_the_filter_off_bans_nobody() {
    let bot = Bot::new(&[Flag::PhraseBan]).await;
    assert!(bot.post(text("zebra quartz")).await.is_empty());
    let bot = Bot::new(&[]).await;
    assert!(bot.post(text(BLOCKED)).await.is_empty());
}

#[tokio::test]
async fn a_refused_phrase_ban_still_deletes_the_message_and_claims_nothing() {
    let bot = Bot::new(&[Flag::PhraseBan]).await;
    bot.telegram.lock().unwrap().refuse = vec!["banChatMember"];
    assert_eq!(
        bot.post(text(BLOCKED)).await,
        ["banChatMember for good", DELETED]
    );
    assert!(bot.causes().await.is_empty());
}
