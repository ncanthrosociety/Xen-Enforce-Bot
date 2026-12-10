//! What the timed check does for a member who has verified, with time given rather than waited.

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router as Web;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::Uri;
use common::{migrated_store_and_settings, raw_pool};
use serde_json::{Value, json};
use sqlx::Executor;
use tokio::net::TcpListener;
use xeb::bot::{Handler, Hooks, Router, Services, Task, Verified, VerifiedHandler};
use xeb::config::Settings;
use xeb::crypto::Secret;
use xeb::settings::Groups;
use xeb::shutdown::Shutdown;
use xeb::store::{
    Flag, GroupId, GroupSettings, NewVerification, TextSetting, UserId, Verification,
};
use xeb::telegram::{Client, User};
use xeb::verification::check::check;

const GROUP: GroupId = GroupId(-1009999);
const ALICE: UserId = UserId(21520579);
const BOB: UserId = UserId(777_777_001);
const NOW: i64 = 1_800_000_000;
const NAME: &str = "<b>Eve</b>";

#[derive(Default)]
struct Telegram {
    /// Each call as "method detail".
    calls: Vec<String>,
    refused: Vec<&'static str>,
    next_id: i64,
}

async fn answer(State(telegram): State<Arc<Mutex<Telegram>>>, uri: Uri, body: Bytes) -> String {
    let field = |name: &str| {
        form_urlencoded::parse(&body)
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.into_owned())
            .unwrap_or_default()
    };
    let method = uri.path().rsplit('/').next().unwrap().to_string();
    let mut telegram = telegram.lock().unwrap();
    let detail = match method.as_str() {
        "deleteMessage" => field("message_id"),
        "getChatMember" => field("user_id"),
        "sendMessage" => format!("{}{}", field("parse_mode"), field("text")),
        _ => String::new(),
    };
    telegram.calls.push(format!("{method} {detail}"));
    if telegram.refused.iter().any(|m| *m == method) {
        return json!({"ok": false, "error_code": 400, "description": "no"}).to_string();
    }
    telegram.next_id += 1;
    let result: Value = match method.as_str() {
        "getChatMember" => {
            json!({"status": "member", "user": {"id": 1, "first_name": NAME}})
        }
        "sendMessage" => json!({"message_id": 900 + telegram.next_id, "chat": {"id": GROUP.0}}),
        _ => json!(true),
    };
    json!({"ok": true, "result": result}).to_string()
}

struct Bot {
    services: Services,
    settings: Settings,
    telegram: Arc<Mutex<Telegram>>,
}

impl Bot {
    async fn new() -> Bot {
        let telegram = Arc::new(Mutex::new(Telegram::default()));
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
        Bot {
            services,
            settings,
            telegram,
        }
    }

    /// A member challenged with these message IDs, verified if asked.
    async fn member(&self, user: UserId, welcome: i64, verified: bool) -> i64 {
        let link = format!("link-{welcome}-0000000000000000000000");
        let id = self
            .services
            .store
            .create_verification(&NewVerification {
                user,
                group: GROUP,
                challenge: &link,
                created_at: NOW,
                expires_at: NOW + 1800,
                muted: false,
                message_id: Some(welcome),
                join_message_id: Some(welcome + 1),
            })
            .await
            .unwrap();
        if verified {
            self.services.store.mark_verified(&link, NOW).await.unwrap();
        }
        id
    }

    async fn check(&self) -> Vec<String> {
        check(&self.services, &[], &Shutdown::default(), NOW).await;
        self.calls()
    }

    fn calls(&self) -> Vec<String> {
        std::mem::take(&mut self.telegram.lock().unwrap().calls)
    }

    fn refuse(&self, methods: &[&'static str]) {
        self.telegram.lock().unwrap().refused = methods.to_vec();
    }

    async fn notified(&self, id: i64) -> bool {
        self.services
            .store
            .verification(id)
            .await
            .unwrap()
            .unwrap()
            .notified
    }
}

const ANNOUNCED: &str =
    "sendMessage HTML&lt;b&gt;Eve&lt;/b&gt; has successfully completed verification.";

#[tokio::test]
async fn success_deletes_both_messages_announces_once_and_queues_the_announcement() {
    let bot = Bot::new().await;
    let id = bot.member(ALICE, 10, true).await;
    bot.services.store.add_failure(ALICE, GROUP).await.unwrap();
    assert_eq!(
        bot.check().await,
        [
            "deleteMessage 10",
            "deleteMessage 11",
            "getChatMember 21520579",
            ANNOUNCED
        ]
    );
    assert!(bot.notified(id).await);
    assert_eq!(bot.services.store.failures(ALICE, GROUP).await.unwrap(), 0);
    let store = &bot.services.store;
    assert!(store.due_cleanups(NOW + 30).await.unwrap().is_empty());
    let queued = store.due_cleanups(NOW + 31).await.unwrap();
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].message_id, 904);
    assert!(bot.check().await.is_empty(), "announced twice");
}

#[tokio::test]
async fn the_join_message_stays_and_nothing_is_said_when_the_group_says_so() {
    let bot = Bot::new().await;
    let groups = &bot.services.groups;
    groups
        .set_flag(GROUP, Flag::DontDeleteJoinMessage, true)
        .await
        .unwrap();
    groups
        .set_flag(GROUP, Flag::VerifyAnnounce, false)
        .await
        .unwrap();
    bot.member(ALICE, 10, true).await;
    assert_eq!(bot.check().await, ["deleteMessage 10"]);
}

#[tokio::test]
async fn a_groups_own_message_is_used_when_longer_than_two_characters() {
    let bot = Bot::new().await;
    let set = |value: &'static str| {
        bot.services
            .groups
            .set_text(GROUP, TextSetting::VerifyMessage, value)
    };
    set("<i>In</i> %NAME!").await.unwrap();
    bot.member(ALICE, 10, true).await;
    assert_eq!(
        bot.check().await.last().unwrap(),
        "sendMessage HTML<i>In</i> &lt;b&gt;Eve&lt;/b&gt;!"
    );
    set("ok").await.unwrap();
    bot.member(ALICE, 20, true).await;
    assert_eq!(bot.check().await.last().unwrap(), ANNOUNCED);
}

#[tokio::test]
async fn members_who_have_not_verified_are_left_alone() {
    let bot = Bot::new().await;
    bot.member(ALICE, 10, false).await;
    assert!(bot.check().await.is_empty());
}

#[tokio::test]
async fn an_unreadable_record_does_not_hold_up_the_others() {
    let bot = Bot::new().await;
    let broken = bot.member(ALICE, 10, true).await;
    let good = bot.member(BOB, 20, true).await;
    raw_pool(&bot.settings)
        .await
        .execute(sqlx::AssertSqlSafe(format!(
            "UPDATE verify SET user_enc = '\\x00' WHERE id = {broken}"
        )))
        .await
        .unwrap();
    let calls = bot.check().await;
    assert_eq!(calls[0], "deleteMessage 20", "{calls:?}");
    assert!(bot.notified(good).await);
}

#[tokio::test]
async fn refusals_are_survived() {
    let bot = Bot::new().await;
    bot.refuse(&["deleteMessage", "getChatMember"]);
    let first = bot.member(ALICE, 10, true).await;
    let second = bot.member(BOB, 20, true).await;
    let calls = bot.check().await;
    assert_eq!(calls.len(), 6, "{calls:?}");
    assert!(!calls.iter().any(|c| c.starts_with("sendMessage")));
    assert!(bot.notified(first).await && bot.notified(second).await);
}

struct Notes(Arc<Mutex<Vec<(UserId, bool)>>>);

impl VerifiedHandler for Notes {
    fn name(&self) -> &'static str {
        "notes"
    }
    fn verified<'a>(
        &'a self,
        _: &'a Services,
        record: &'a Verification,
        _: &'a GroupSettings,
    ) -> Task<'a, Verified> {
        Box::pin(async move {
            self.0.lock().unwrap().push((record.user, record.muted));
            panic!("after noting")
        })
    }
}

#[tokio::test]
async fn others_are_told_of_a_verification_and_their_failure_changes_nothing() {
    let bot = Bot::new().await;
    bot.member(ALICE, 10, true).await;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let handlers: Vec<Box<dyn VerifiedHandler>> = vec![Box::new(Notes(seen.clone()))];
    check(&bot.services, &handlers, &Shutdown::default(), NOW).await;
    assert_eq!(*seen.lock().unwrap(), [(ALICE, false)]);
    assert_eq!(bot.calls().last().unwrap(), ANNOUNCED);
}

#[tokio::test]
async fn nothing_more_is_started_once_a_stop_is_requested() {
    let bot = Bot::new().await;
    bot.member(ALICE, 10, true).await;
    let shutdown = Shutdown::default();
    shutdown.request();
    check(&bot.services, &[], &shutdown, NOW).await;
    assert!(bot.calls().is_empty());
}

#[tokio::test]
async fn the_bot_checks_as_it_starts_and_stops_when_asked() {
    let bot = Bot::new().await;
    // Verified while the bot was off.
    let id = bot.member(ALICE, 10, true).await;
    let me: User = serde_json::from_value(json!({"id": 1, "is_bot": true})).unwrap();
    let mut hooks = Hooks::default();
    xeb::verification::add(&mut hooks, "https://x/?actid=%s");
    let router = Router::new(hooks, bot.services.clone(), me);
    let shutdown = Shutdown::default();
    let running = {
        let shutdown = shutdown.clone();
        tokio::spawn(async move { router.background(&shutdown).await })
    };
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(bot.notified(id).await);
    assert!(!running.is_finished());
    shutdown.request();
    tokio::time::timeout(Duration::from_secs(2), running)
        .await
        .expect("did not stop")
        .unwrap();
}
