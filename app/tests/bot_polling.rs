//! The polling loop: order, confirming, stale messages, held joins and stopping.
//! Telegram is a fake that confirms and holds polls as the real one does.

mod common;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::Uri;
use common::{admin_connection, migrated_store_and_settings, raw_pool};
use serde_json::{Value, json};
use sqlx::Executor;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use xeb::bot::{self, BotError, Handler, Incoming};
use xeb::config::Settings;
use xeb::crypto::Secret;
use xeb::settings::Groups;
use xeb::shutdown::Shutdown;
use xeb::telegram::Client;

const GROUP: i64 = -1009999;

#[derive(Default)]
struct Telegram {
    /// Updates not yet confirmed.
    pending: Vec<Value>,
    /// Every getUpdates: (offset, limit, timeout).
    polls: Vec<(i64, i64, i64)>,
    failing_confirms: usize,
    /// Telegram stops accepting the token.
    revoked: bool,
    next_id: i64,
}

type Shared = Arc<Mutex<Telegram>>;

async fn answer(State(telegram): State<Shared>, uri: Uri, body: Bytes) -> String {
    if uri.path().ends_with("/getMe") {
        return json!({"ok": true, "result": {"id": 1, "is_bot": true, "first_name": "T",
            "username": "TestBot"}})
        .to_string();
    }
    let field = |name: &str| -> i64 {
        form_urlencoded::parse(&body)
            .find(|(n, _)| n == name)
            .and_then(|(_, v)| v.parse().ok())
            .unwrap_or(0)
    };
    let (offset, limit, timeout) = (field("offset"), field("limit"), field("timeout"));
    {
        let mut t = telegram.lock().unwrap();
        t.polls.push((offset, limit, timeout));
        if t.revoked {
            return json!({"ok": false, "error_code": 401, "description": "Unauthorized"})
                .to_string();
        }
        if limit == 1 && timeout == 0 && t.failing_confirms > 0 {
            t.failing_confirms -= 1;
            return json!({"ok": false, "error_code": 502, "description": "Bad Gateway"})
                .to_string();
        }
        t.pending
            .retain(|u| u["update_id"].as_i64().unwrap() >= offset);
    }
    let until = Instant::now() + Duration::from_secs(u64::try_from(timeout).unwrap());
    loop {
        let found: Vec<Value> = telegram
            .lock()
            .unwrap()
            .pending
            .iter()
            .take(usize::try_from(limit).unwrap())
            .cloned()
            .collect();
        if !found.is_empty() || Instant::now() >= until {
            return json!({"ok": true, "result": found}).to_string();
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn now() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs(),
    )
    .unwrap()
}

fn message(text: &str) -> Value {
    json!({"message_id": 1, "date": now(), "chat": {"id": GROUP},
        "from": {"id": 21520579, "first_name": "Alice"}, "text": text})
}

fn join(text: &str) -> Value {
    let mut join = message(text);
    join["new_chat_members"] = json!([{"id": 7, "first_name": "Bob"}]);
    join
}

fn push_as(telegram: &Shared, kind: &str, content: Value) -> i64 {
    let mut t = telegram.lock().unwrap();
    t.next_id += 1;
    let id = t.next_id;
    let mut update = json!({"update_id": id});
    update[kind] = content;
    t.pending.push(update);
    id
}

fn push(telegram: &Shared, content: Value) -> i64 {
    push_as(telegram, "message", content)
}

fn pending(telegram: &Shared) -> Vec<i64> {
    telegram
        .lock()
        .unwrap()
        .pending
        .iter()
        .map(|u| u["update_id"].as_i64().unwrap())
        .collect()
}

/// Records what it is given, and whether it was already confirmed when it arrived.
#[derive(Clone)]
struct Recorder {
    telegram: Shared,
    seen: Arc<Mutex<Vec<(i64, String, bool)>>>,
    delay: Duration,
    finished: Arc<Mutex<Vec<String>>>,
}

impl Handler for Recorder {
    /// Like the timed checks: goes on until a stop is requested.
    async fn background(&self, shutdown: &Shutdown) {
        shutdown.wait().await;
    }

    async fn handle(&self, incoming: Incoming) {
        let text = incoming.message.text.clone().unwrap_or_default();
        let confirmed = !pending(&self.telegram).contains(&incoming.update_id);
        assert_eq!(incoming.settings.group_id.0, GROUP);
        self.seen
            .lock()
            .unwrap()
            .push((incoming.update_id, text.clone(), confirmed));
        tokio::time::sleep(self.delay).await;
        self.finished.lock().unwrap().push(text);
    }
}

struct Bot {
    telegram: Shared,
    recorder: Recorder,
    settings: Settings,
    shutdown: Shutdown,
    base: String,
}

impl Bot {
    async fn new(delay: Duration) -> Bot {
        let telegram: Shared = Arc::default();
        let app = Router::new().fallback(answer).with_state(telegram.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        let (_, settings) = migrated_store_and_settings().await;
        let recorder = Recorder {
            telegram: telegram.clone(),
            seen: Arc::default(),
            delay,
            finished: Arc::default(),
        };
        Bot {
            telegram,
            recorder,
            settings,
            shutdown: Shutdown::default(),
            base,
        }
    }

    async fn start(&self) -> JoinHandle<Result<(), BotError>> {
        let store = xeb::store::Store::connect(&self.settings).await.unwrap();
        let client = Client::new(Some(&self.base), Secret::new("1:t")).unwrap();
        let recorder = self.recorder.clone();
        tokio::spawn(bot::run(
            client,
            Groups::new(store),
            move |_| recorder,
            self.shutdown.clone(),
        ))
    }

    fn texts(&self) -> Vec<String> {
        self.recorder
            .seen
            .lock()
            .unwrap()
            .iter()
            .map(|(_, text, _)| text.clone())
            .collect()
    }

    async fn until_seen(&self, text: &str) {
        wait_for(text, Duration::from_secs(40), || {
            self.texts().iter().any(|t| t == text)
        })
        .await;
    }

    async fn stop(&self, running: JoinHandle<Result<(), BotError>>) {
        self.shutdown.request();
        tokio::time::timeout(Duration::from_secs(10), running)
            .await
            .expect("did not stop")
            .unwrap()
            .unwrap();
    }

    /// Makes the database refuse everything, or accept again.
    async fn database(&self, reachable: bool) {
        let name = &self.settings.database.name;
        let mut admin = admin_connection().await;
        admin
            .execute(sqlx::AssertSqlSafe(format!(
                r#"ALTER DATABASE "{name}" WITH ALLOW_CONNECTIONS {reachable}"#
            )))
            .await
            .unwrap();
        if !reachable {
            sqlx::query(
                "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = $1",
            )
            .bind(name)
            .execute(&mut admin)
            .await
            .unwrap();
        }
    }
}

async fn wait_for(what: &str, limit: Duration, condition: impl Fn() -> bool) {
    let started = Instant::now();
    while !condition() {
        assert!(started.elapsed() < limit, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn updates_are_handled_in_order_and_confirmed_first() {
    let bot = Bot::new(Duration::ZERO).await;
    for text in ["one", "two", "three"] {
        push(&bot.telegram, message(text));
    }
    let running = bot.start().await;
    bot.until_seen("three").await;
    assert_eq!(bot.texts(), ["one", "two", "three"]);
    let seen = bot.recorder.seen.lock().unwrap().clone();
    assert!(seen.iter().all(|(_, _, confirmed)| *confirmed), "{seen:?}");
    let first = bot.telegram.lock().unwrap().polls[..3].to_vec();
    assert_eq!(first, [(0, 100, 25), (2, 1, 0), (3, 1, 0)]);
    bot.stop(running).await;
}

#[tokio::test]
async fn nothing_is_handled_until_confirming_works_and_then_nothing_is_lost() {
    let bot = Bot::new(Duration::ZERO).await;
    bot.telegram.lock().unwrap().failing_confirms = 2;
    push(&bot.telegram, message("one"));
    push(&bot.telegram, message("two"));
    let started = Instant::now();
    let running = bot.start().await;
    bot.until_seen("two").await;
    // Two failed confirmations, each followed by a pause.
    assert!(started.elapsed() >= Duration::from_secs(3));
    assert_eq!(bot.texts(), ["one", "two"]);
    bot.stop(running).await;
}

#[tokio::test]
async fn old_messages_are_ignored_but_joins_of_any_age_are_not() {
    let bot = Bot::new(Duration::ZERO).await;
    let long_ago = now() - 100_000;
    let aged = |mut content: Value, date: i64| {
        content["date"] = json!(date);
        content
    };
    push(&bot.telegram, aged(message("old"), long_ago));
    push(&bot.telegram, aged(message("just too old"), now() - 302));
    push(&bot.telegram, aged(message("still fresh"), now() - 290));
    push(&bot.telegram, aged(join("old join"), long_ago));
    let mut edited = aged(message("old, edited now"), long_ago);
    edited["edit_date"] = json!(now());
    push_as(&bot.telegram, "edited_message", edited);
    push_as(&bot.telegram, "channel_post", message("a channel post"));
    push(&bot.telegram, message("last"));
    let running = bot.start().await;
    bot.until_seen("last").await;
    assert_eq!(
        bot.texts(),
        ["still fresh", "old join", "old, edited now", "last"]
    );
    wait_for("all confirmed", Duration::from_secs(5), || {
        pending(&bot.telegram).is_empty()
    })
    .await;
    bot.stop(running).await;
}

#[tokio::test]
async fn an_idle_bot_asks_rarely() {
    let bot = Bot::new(Duration::ZERO).await;
    let running = bot.start().await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    let polls = bot.telegram.lock().unwrap().polls.clone();
    assert_eq!(polls, [(0, 100, 25)]);
    bot.stop(running).await;
}

#[tokio::test]
async fn a_join_waits_for_the_database_and_holds_back_what_follows() {
    let bot = Bot::new(Duration::ZERO).await;
    let running = bot.start().await;
    // Its settings are cached: that must not be enough for a join.
    push(&bot.telegram, message("before"));
    bot.until_seen("before").await;
    bot.database(false).await;
    let held = push(&bot.telegram, join("held join"));
    let behind = push(&bot.telegram, message("behind it"));
    tokio::time::sleep(Duration::from_secs(8)).await;
    assert_eq!(bot.texts(), ["before"]);
    assert_eq!(pending(&bot.telegram), [held, behind]);
    bot.database(true).await;
    bot.until_seen("behind it").await;
    assert_eq!(bot.texts(), ["before", "held join", "behind it"]);
    bot.stop(running).await;
}

#[tokio::test]
async fn a_stop_during_a_held_join_leaves_it_for_next_time() {
    let bot = Bot::new(Duration::ZERO).await;
    let running = bot.start().await;
    push(&bot.telegram, message("before"));
    bot.until_seen("before").await;
    bot.database(false).await;
    let held = push(&bot.telegram, join("held join"));
    tokio::time::sleep(Duration::from_secs(2)).await;
    bot.stop(running).await;
    assert_eq!(bot.texts(), ["before"]);
    assert_eq!(pending(&bot.telegram), [held]);
    bot.database(true).await;
}

#[tokio::test]
async fn a_group_whose_settings_cannot_be_read_is_skipped_and_blocks_nothing() {
    let bot = Bot::new(Duration::ZERO).await;
    let pool = raw_pool(&bot.settings).await;
    pool.execute("ALTER TABLE configs ADD COLUMN test_required integer NOT NULL")
        .await
        .unwrap();
    push(&bot.telegram, join("a join"));
    push(&bot.telegram, message("a message"));
    let running = bot.start().await;
    wait_for("both confirmed", Duration::from_secs(10), || {
        pending(&bot.telegram).is_empty()
    })
    .await;
    assert!(bot.texts().is_empty());
    pool.execute("ALTER TABLE configs DROP COLUMN test_required")
        .await
        .unwrap();
    push(&bot.telegram, message("afterwards"));
    bot.until_seen("afterwards").await;
    assert_eq!(bot.texts(), ["afterwards"]);
    bot.stop(running).await;
}

#[tokio::test]
async fn a_token_revoked_mid_run_ends_the_bot_and_the_work_beside_it() {
    let bot = Bot::new(Duration::ZERO).await;
    bot.telegram.lock().unwrap().revoked = true;
    let running = bot.start().await;
    let ended = tokio::time::timeout(Duration::from_secs(10), running)
        .await
        .expect("it hung")
        .unwrap();
    assert!(matches!(ended, Err(BotError::TokenRejected)), "{ended:?}");
}

#[tokio::test]
async fn a_stop_lets_the_update_in_hand_finish_and_takes_no_more() {
    let bot = Bot::new(Duration::from_secs(2)).await;
    push(&bot.telegram, message("in hand"));
    let next = push(&bot.telegram, message("not started"));
    let running = bot.start().await;
    bot.until_seen("in hand").await;
    bot.stop(running).await;
    assert_eq!(*bot.recorder.finished.lock().unwrap(), ["in hand"]);
    assert_eq!(bot.texts(), ["in hand"]);
    assert_eq!(pending(&bot.telegram), [next]);
}
