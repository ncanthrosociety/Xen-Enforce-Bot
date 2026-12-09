//! What happens to someone joining a group with filters on. Telegram is a fake that can refuse;
//! the database is real.

mod common;

use std::sync::{Arc, Mutex};

use axum::Router as Web;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::Uri;
use common::migrated_store;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use xeb::bot::{Handler, Hooks, Incoming, Router, Services};
use xeb::crypto::Secret;
use xeb::settings::Groups;
use xeb::shutdown::Shutdown;
use xeb::store::{Flag, GroupId, UserId, Verification};
use xeb::telegram::{Client, Message};
use xeb::verification::check::check;

const GROUP: GroupId = GroupId(-1009999);
const ALICE: i64 = 21520579;
const JOIN: i64 = 55;

#[derive(Default)]
struct Telegram {
    calls: Vec<String>,
    /// Methods answered with a refusal.
    refuse: Vec<&'static str>,
    /// Methods answered as if Telegram were out of order.
    down: Vec<&'static str>,
    photos: u64,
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
        "sendMessage" => field("text").chars().take(40).collect(),
        "restrictChatMember" => {
            let permissions: Value = serde_json::from_str(&field("permissions")).unwrap();
            match permissions["can_send_messages"].as_bool() {
                Some(true) => "unmute".into(),
                _ => "mute".into(),
            }
        }
        "banChatMember" => {
            let until: u64 = field("until_date").parse().unwrap_or(0);
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs();
            // To the nearest ten seconds.
            format!("{}", (until.saturating_sub(now) + 5) / 10 * 10)
        }
        _ => String::new(),
    };
    let mut telegram = telegram.lock().unwrap();
    telegram.calls.push(format!("{method} {detail}"));
    if telegram.refuse.contains(&method.as_str()) {
        return json!({"ok": false, "error_code": 400, "description": "no"}).to_string();
    }
    if telegram.down.contains(&method.as_str()) {
        return json!({"ok": false, "error_code": 502, "description": "Bad Gateway"}).to_string();
    }
    let result = match method.as_str() {
        "getChatMember" => json!({"status": "member", "user": {"id": ALICE, "first_name": "Al"}}),
        "sendMessage" => json!({"message_id": 900, "chat": {"id": GROUP.0}}),
        "getUserProfilePhotos" => json!({"total_count": telegram.photos}),
        _ => json!(true),
    };
    json!({"ok": true, "result": result}).to_string()
}

struct Bot {
    router: Router,
    services: Services,
    telegram: Shared,
}

impl Bot {
    async fn new(on: &[Flag]) -> Bot {
        let telegram = Shared::default();
        telegram.lock().unwrap().photos = 1;
        let app = Web::new().fallback(answer).with_state(telegram.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        let store = migrated_store().await;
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
        xeb::moderation::add(&mut hooks, Default::default());
        xeb::verification::add(&mut hooks, "https://verify.example.org/?actid=%s");
        Bot {
            router: Router::new(hooks, services.clone(), me),
            services,
            telegram,
        }
    }

    /// Alice joins, with these extra fields; returns what Telegram was asked.
    async fn join(&self, extra: Value) -> Vec<String> {
        let mut member = json!({"id": ALICE, "first_name": "Alice"});
        for (name, value) in extra.as_object().unwrap() {
            member[name] = value.clone();
        }
        let message: Message = serde_json::from_value(json!({
            "message_id": JOIN, "chat": {"id": GROUP.0},
            "from": member, "new_chat_members": [member]
        }))
        .unwrap();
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

    async fn record(&self) -> Option<Verification> {
        let store = &self.services.store;
        let found = store.latest_verification(UserId(ALICE), GROUP).await;
        found.unwrap()
    }

    /// The messages queued for deletion once their time is up.
    async fn queued(&self) -> Vec<i64> {
        let due = self.services.store.due_cleanups(i64::MAX / 2).await;
        let mut ids: Vec<i64> = due.unwrap().iter().map(|e| e.message_id).collect();
        ids.sort_unstable();
        ids
    }
}

const ALL_REMOVING: [Flag; 3] = [Flag::AttackMode, Flag::KickNoHandle, Flag::KickNoIcons];

fn challenged(calls: &[String]) -> bool {
    calls.iter().any(|c| c.starts_with("sendMessage Welcome"))
}

#[tokio::test]
async fn each_filter_removes_for_its_own_time_and_cause() {
    for (flag, seconds, cause, reply) in [
        (Flag::AttackMode, 360, "ATTACKMODEON", "attack mode"),
        (Flag::KickNoHandle, 120, "KICKNOHANDLE", "handle"),
        (Flag::KickNoIcons, 120, "KICKNOICONS", "icons"),
    ] {
        let bot = Bot::new(&[flag]).await;
        bot.telegram.lock().unwrap().photos = 0;
        let calls = bot.join(json!({})).await;
        assert!(
            calls.contains(&format!("banChatMember {seconds}")),
            "{calls:?}"
        );
        assert!(!challenged(&calls), "{calls:?}");
        assert!(
            calls.last().unwrap().starts_with("sendMessage Alice"),
            "{reply}"
        );
        assert_eq!(bot.causes().await, [cause]);
        assert_eq!(bot.queued().await, [JOIN, 900]);
        assert!(bot.record().await.is_none());
    }
}

#[tokio::test]
async fn the_first_filter_that_removes_ends_the_join() {
    for (on, cause) in [
        (&ALL_REMOVING[..], "ATTACKMODEON"),
        (&ALL_REMOVING[1..], "KICKNOHANDLE"),
    ] {
        let bot = Bot::new(on).await;
        bot.telegram.lock().unwrap().photos = 0;
        let calls = bot.join(json!({})).await;
        assert_eq!(calls.len(), 2, "{calls:?}");
        assert_eq!(bot.causes().await, [cause]);
    }
}

#[tokio::test]
async fn a_member_who_passes_or_a_group_with_nothing_on_is_challenged() {
    for (on, extra) in [
        (&[][..], json!({})),
        (&ALL_REMOVING[1..], json!({"username": "alice_a"})),
    ] {
        let bot = Bot::new(on).await;
        let calls = bot.join(extra).await;
        assert!(challenged(&calls), "{calls:?}");
        assert!(!calls.iter().any(|c| c.starts_with("banChatMember")));
        assert!(bot.record().await.is_some());
    }
}

#[tokio::test]
async fn a_photo_lookup_that_fails_removes_nobody() {
    let bot = Bot::new(&[Flag::KickNoIcons]).await;
    bot.telegram.lock().unwrap().photos = 0;
    bot.telegram.lock().unwrap().refuse = vec!["getUserProfilePhotos"];
    let calls = bot.join(json!({})).await;
    assert!(!calls.iter().any(|c| c.starts_with("banChatMember")));
    assert!(challenged(&calls), "{calls:?}");
    assert!(bot.causes().await.is_empty());
}

#[tokio::test]
async fn a_refused_ban_claims_nothing_and_the_member_is_still_challenged() {
    let bot = Bot::new(&[Flag::AttackMode]).await;
    bot.telegram.lock().unwrap().refuse = vec!["banChatMember"];
    let calls = bot.join(json!({})).await;
    assert!(challenged(&calls), "{calls:?}");
    assert!(
        !calls.iter().any(|c| c.contains("was removed")),
        "{calls:?}"
    );
    assert!(bot.causes().await.is_empty());
    assert!(bot.queued().await.is_empty());
}

const MUTE: &str = "restrictChatMember mute";
const UNMUTE: &str = "restrictChatMember unmute";

impl Bot {
    /// Alice passes the page, then the timed check runs; returns what Telegram was asked.
    async fn verify_and_check(&self) -> Vec<String> {
        let id = self.record().await.unwrap();
        if !id.verified {
            let store = &self.services.store;
            assert!(store.verify_member(UserId(ALICE), GROUP, 1).await.unwrap());
        }
        self.check().await
    }

    async fn check(&self) -> Vec<String> {
        let handlers = xeb::moderation::verified_handlers();
        check(&self.services, &handlers, &Shutdown::default(), 2).await;
        std::mem::take(&mut self.telegram.lock().unwrap().calls)
    }

    async fn off(&self, flag: Flag) {
        let groups = &self.services.groups;
        groups.set_flag(GROUP, flag, false).await.unwrap();
    }
}

fn count(calls: &[String], wanted: &str) -> usize {
    calls.iter().filter(|c| *c == wanted).count()
}

#[tokio::test]
async fn a_muted_member_is_challenged_and_unmuted_once_verified() {
    let bot = Bot::new(&[Flag::VerifyMute]).await;
    let calls = bot.join(json!({})).await;
    assert_eq!(calls[0], MUTE);
    assert!(challenged(&calls), "{calls:?}");
    assert!(bot.record().await.unwrap().muted);
    // The filter being switched off meanwhile changes nothing.
    bot.off(Flag::VerifyMute).await;
    let calls = bot.verify_and_check().await;
    assert_eq!(count(&calls, UNMUTE), 1, "{calls:?}");
    assert!(!bot.record().await.unwrap().muted);
}

#[tokio::test]
async fn a_member_the_bot_did_not_mute_is_left_alone() {
    let bot = Bot::new(&[]).await;
    bot.join(json!({})).await;
    let groups = &bot.services.groups;
    groups
        .set_flag(GROUP, Flag::VerifyMute, true)
        .await
        .unwrap();
    let calls = bot.verify_and_check().await;
    assert!(!calls.contains(&UNMUTE.to_string()), "{calls:?}");
}

#[tokio::test]
async fn a_removed_member_is_not_muted() {
    let bot = Bot::new(&[Flag::AttackMode, Flag::VerifyMute]).await;
    let calls = bot.join(json!({})).await;
    assert!(!calls.contains(&MUTE.to_string()), "{calls:?}");
}

#[tokio::test]
async fn a_mute_with_no_challenge_delivered_is_lifted_at_once() {
    let bot = Bot::new(&[Flag::VerifyMute]).await;
    bot.telegram.lock().unwrap().refuse = vec!["sendMessage"];
    let calls = bot.join(json!({})).await;
    assert_eq!(calls.last().unwrap(), UNMUTE, "{calls:?}");
    assert!(bot.record().await.is_none());
}

#[tokio::test]
async fn a_refused_mute_is_not_recorded_but_one_without_an_answer_is() {
    let bot = Bot::new(&[Flag::VerifyMute]).await;
    bot.telegram.lock().unwrap().refuse = vec!["restrictChatMember"];
    bot.join(json!({})).await;
    assert!(!bot.record().await.unwrap().muted);
    bot.telegram.lock().unwrap().refuse = Vec::new();
    bot.telegram.lock().unwrap().down = vec!["restrictChatMember"];
    bot.join(json!({})).await;
    assert!(bot.record().await.unwrap().muted);
}

#[tokio::test]
async fn rejoining_keeps_a_mute_not_yet_lifted() {
    let bot = Bot::new(&[Flag::VerifyMute]).await;
    bot.join(json!({})).await;
    bot.off(Flag::VerifyMute).await;
    bot.join(json!({})).await;
    assert!(bot.record().await.unwrap().muted);
}

#[tokio::test]
async fn while_telegram_cannot_be_asked_the_unmute_waits_and_nothing_is_announced() {
    let bot = Bot::new(&[Flag::VerifyMute]).await;
    bot.join(json!({})).await;
    bot.telegram.lock().unwrap().down = vec!["restrictChatMember"];
    let calls = bot.verify_and_check().await;
    assert_eq!(calls, [UNMUTE]);
    let record = bot.record().await.unwrap();
    assert!(record.muted && !record.notified);
    bot.telegram.lock().unwrap().down = Vec::new();
    let calls = bot.check().await;
    assert_eq!(calls[0], UNMUTE);
    assert!(
        calls.iter().any(|c| c.starts_with("sendMessage Al has")),
        "{calls:?}"
    );
    assert!(bot.check().await.is_empty());
}

#[tokio::test]
async fn a_refused_unmute_is_not_tried_again() {
    let bot = Bot::new(&[Flag::VerifyMute]).await;
    bot.join(json!({})).await;
    bot.telegram.lock().unwrap().refuse = vec!["restrictChatMember"];
    bot.verify_and_check().await;
    assert!(bot.record().await.unwrap().notified);
    assert!(bot.check().await.is_empty());
}
