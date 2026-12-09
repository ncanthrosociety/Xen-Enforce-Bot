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
use xeb::store::{Flag, GroupId, UserId, Verification};
use xeb::telegram::{Client, Message};

const GROUP: GroupId = GroupId(-1009999);
const ALICE: i64 = 21520579;
const JOIN: i64 = 55;

#[derive(Default)]
struct Telegram {
    calls: Vec<String>,
    /// Methods answered with a refusal.
    refuse: Vec<&'static str>,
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
    let result = match method.as_str() {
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
        xeb::moderation::add(&mut hooks);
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
