//! The verification commands, sent through the router by an admin. Telegram is a fake that can
//! refuse messages; the database is real.

mod common;

use std::sync::{Arc, Mutex};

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
use xeb::settings::Groups;
use xeb::store::{GroupId, NewVerification, UserId, Verification};
use xeb::telegram::{Client, Message};

const GROUP: GroupId = GroupId(-1009999);
const ENDPOINT: &str = "https://verify.example.org/?actid=%s";
const SET: &str = "The join message has been successfully changed.";

#[derive(Default)]
struct Telegram {
    /// (text, whether it was sent as HTML)
    sent: Vec<(String, bool)>,
    /// Messages holding this are refused, or answered with nothing readable.
    refuse: Option<&'static str>,
    garble: Option<&'static str>,
}

type Shared = Arc<Mutex<Telegram>>;

async fn answer(State(telegram): State<Shared>, uri: Uri, body: Bytes) -> String {
    if uri.path().ends_with("/getChatMember") {
        return json!({"ok": true, "result": {"status": "creator"}}).to_string();
    }
    assert!(uri.path().ends_with("/sendMessage"), "{}", uri.path());
    let field = |name: &str| {
        form_urlencoded::parse(&body)
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.into_owned())
    };
    let (text, html) = (field("text").unwrap(), field("parse_mode").is_some());
    let mut telegram = telegram.lock().unwrap();
    telegram.sent.push((text.clone(), html));
    if telegram.refuse.is_some_and(|no| text.contains(no)) {
        return json!({"ok": false, "error_code": 400, "description": "can't parse entities"})
            .to_string();
    }
    if telegram.garble.is_some_and(|no| text.contains(no)) {
        return "<html>".to_string();
    }
    json!({"ok": true, "result": {"message_id": 900, "chat": {"id": GROUP.0}}}).to_string()
}

struct Bot {
    router: Router,
    services: Services,
    settings: Settings,
    telegram: Shared,
}

fn admin() -> Value {
    json!({"id": 21520579, "first_name": "<Ada>"})
}

impl Bot {
    async fn new() -> Bot {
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
        let me = serde_json::from_value(json!({"id": 1, "is_bot": true, "username": "TestBot"}))
            .unwrap();
        let mut hooks = Hooks::default();
        xeb::verification::add(&mut hooks, ENDPOINT);
        Bot {
            router: Router::new(hooks, services.clone(), me),
            services,
            settings,
            telegram,
        }
    }

    /// Sends a message with these extra fields; returns what the bot sent.
    async fn send(&self, text: &str, extra: Value) -> Vec<(String, bool)> {
        let mut message = json!({
            "message_id": 55, "chat": {"id": GROUP.0}, "from": admin(), "text": text
        });
        for (name, value) in extra.as_object().unwrap() {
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
        std::mem::take(&mut self.telegram.lock().unwrap().sent)
    }

    /// The one reply to a command that sends no preview.
    async fn reply(&self, text: &str) -> String {
        let sent = self.send(text, json!({})).await;
        assert_eq!(sent.len(), 1, "{sent:?}");
        sent[0].0.clone()
    }

    async fn welcome(&self) -> String {
        let settings = self.services.groups.get(GROUP).await.unwrap();
        settings.verifyask.clone()
    }
}

const BOB: i64 = 777_777_001;

fn person(id: i64, name: &str) -> Value {
    json!({"id": id, "first_name": name})
}

/// A message replied to, with these extra fields.
fn replied(extra: Value) -> Value {
    let mut message = json!({"message_id": 40, "chat": {"id": GROUP.0}});
    for (name, value) in extra.as_object().unwrap() {
        message[name] = value.clone();
    }
    json!({"reply_to_message": message})
}

impl Bot {
    async fn challenged(&self, user: i64) {
        let link = format!("link-{user}-0000000000000000000000");
        self.services
            .store
            .create_verification(&NewVerification {
                user: UserId(user),
                group: GROUP,
                challenge: &link,
                created_at: 1000,
                expires_at: 2000,
                muted: false,
                message_id: Some(10),
                join_message_id: Some(11),
            })
            .await
            .unwrap();
        self.services
            .store
            .add_failure(UserId(user), GROUP)
            .await
            .unwrap();
    }

    async fn record(&self, user: i64) -> Verification {
        let store = &self.services.store;
        let found = store.latest_verification(UserId(user), GROUP).await;
        found.unwrap().expect("no record")
    }

    async fn failures(&self, user: i64) -> i32 {
        let store = &self.services.store;
        store.failures(UserId(user), GROUP).await.unwrap()
    }

    async fn xeverify(&self, reply_to: Value) -> Vec<String> {
        let sent = self.send("/xeverify", replied(reply_to)).await;
        sent.into_iter().map(|(text, _)| text).collect()
    }
}

#[tokio::test]
async fn the_author_of_the_message_replied_to_is_verified_and_trusted() {
    let bot = Bot::new().await;
    bot.challenged(BOB).await;
    let said = bot
        .xeverify(json!({"from": person(BOB, "<Bo>"), "text": "hi"}))
        .await;
    assert_eq!(said, ["<Bo> has been verified."]);
    let record = bot.record(BOB).await;
    assert!(record.verified && record.trusted && !record.notified);
    assert_eq!(bot.failures(BOB).await, 0);
}

#[tokio::test]
async fn every_member_a_join_message_announces_is_verified_not_who_added_them() {
    let bot = Bot::new().await;
    bot.challenged(BOB).await;
    bot.challenged(5).await;
    let said = bot
        .xeverify(json!({
            "from": person(5, "Adder"),
            "new_chat_members": [person(BOB, "Bo"), person(6, "Cy")]
        }))
        .await;
    assert_eq!(
        said,
        [
            "Bo has been verified.",
            "There is no verification on record for Cy."
        ]
    );
    assert!(bot.record(BOB).await.verified);
    assert!(!bot.record(5).await.verified);
    assert_eq!(bot.failures(5).await, 1);
}

#[tokio::test]
async fn it_has_to_be_a_reply() {
    let bot = Bot::new().await;
    assert_eq!(
        bot.reply("/xeverify").await,
        "You must reply to a message to use this function."
    );
}

#[tokio::test]
async fn a_verification_that_cannot_be_saved_is_not_confirmed() {
    let bot = Bot::new().await;
    bot.challenged(BOB).await;
    let pool = raw_pool(&bot.settings).await;
    pool.execute("ALTER TABLE verify_attempts RENAME TO attempts_gone")
        .await
        .unwrap();
    let said = bot.xeverify(json!({"from": person(BOB, "Bo")})).await;
    assert!(said[0].contains("couldn't save"), "{said:?}");
    // Both or neither.
    assert!(!bot.record(BOB).await.verified);
}

impl Bot {
    /// (verify time, maximum attempts)
    async fn numbers(&self) -> (i32, Option<i32>) {
        let settings = self.services.groups.get(GROUP).await.unwrap();
        (settings.verifydelay, settings.max_attempts)
    }
}

#[tokio::test]
async fn the_verify_time_is_a_whole_number_of_at_least_one() {
    let bot = Bot::new().await;
    assert!(bot.reply("/xesetverifytime").await.starts_with("Invalid"));
    for bad in ["0", "-1", "1.5", "soon", "2147483648"] {
        assert_eq!(
            bot.reply(&format!("/xesetverifytime {bad}")).await,
            format!("I couldn't understand the value {bad}, it should be a number.")
        );
    }
    assert_eq!(bot.numbers().await.0, 30);
    assert_eq!(
        bot.reply("/xesetverifytime 1").await,
        "Successfully changed the verification time to 1 minutes."
    );
    assert_eq!(bot.numbers().await.0, 1);
}

#[tokio::test]
async fn the_attempt_limit_is_from_one_to_a_hundred_or_off() {
    let bot = Bot::new().await;
    assert!(bot.reply("/xesetmaxattempts").await.starts_with("Invalid"));
    for (number, said, stored) in [
        ("1", "banned for good the first time", Some(1)),
        ("2", "Members now have 2 attempts", Some(2)),
        ("100", "Members now have 100 attempts", Some(100)),
        ("101", "from 1 to 100", Some(100)),
        ("-1", "from 1 to 100", Some(100)),
        ("1.5", "from 1 to 100", Some(100)),
        ("many", "from 1 to 100", Some(100)),
        ("0", "The attempt limit is off.", None),
    ] {
        let reply = bot.reply(&format!("/xesetmaxattempts {number}")).await;
        assert!(reply.contains(said), "{number}: {reply}");
        assert_eq!(bot.numbers().await.1, stored, "{number}");
    }
}

#[tokio::test]
async fn a_number_that_cannot_be_saved_is_not_confirmed() {
    let bot = Bot::new().await;
    bot.services.groups.get(GROUP).await.unwrap();
    let pool = raw_pool(&bot.settings).await;
    pool.execute(
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS \
         $$ BEGIN RAISE EXCEPTION 'test refusal'; END $$; \
         CREATE TRIGGER refuse BEFORE UPDATE ON configs FOR EACH ROW EXECUTE FUNCTION refuse()",
    )
    .await
    .unwrap();
    for command in ["/xesetverifytime 5", "/xesetmaxattempts 5"] {
        let reply = bot.reply(command).await;
        assert!(reply.contains("couldn't save"), "{command}: {reply}");
    }
    assert_eq!(bot.numbers().await, (30, None));
}

#[tokio::test]
async fn an_accepted_preview_is_saved_with_its_line_breaks() {
    let bot = Bot::new().await;
    let text = "<b>Hi</b> %NAME\n%DURATION minutes: %ACTURL";
    let sent = bot
        .send(&format!("/xesetmessage@TestBot\n{text}  \n"), json!({}))
        .await;
    assert_eq!(
        sent,
        [
            (
                "<b>Hi</b> &lt;Ada&gt;\n30 minutes: https://verify.example.org/?actid=preview"
                    .to_string(),
                true
            ),
            (SET.to_string(), false),
        ]
    );
    assert_eq!(bot.welcome().await, text);
}

#[tokio::test]
async fn an_admin_posting_as_the_group_is_previewed_as_a_new_member() {
    let bot = Bot::new().await;
    let sent = bot
        .send(
            "/xesetmessage Welcome %NAME: %ACTURL",
            json!({
                "sender_chat": {"id": GROUP.0},
                "from": {"id": 1087968824, "is_bot": true, "first_name": "Group"}
            }),
        )
        .await;
    assert!(sent[0].0.starts_with("Welcome NewMember: "), "{sent:?}");
}

#[tokio::test]
async fn what_cannot_be_a_welcome_is_refused_without_a_preview() {
    let bot = Bot::new().await;
    for (command, reply) in [
        ("/xesetmessage", "Invalid arguments."),
        ("/xesetmessage   \n ", "Invalid arguments."),
        (
            "/xesetmessage Verify at ACTURL please",
            "The attribute %ACTURL",
        ),
        // Ten characters, counted as Telegram counts them.
        (
            "/xesetmessage 🎉%ACTURL ",
            "That join message is too short.",
        ),
        (
            "/xesetmessage Hi %ACTURL   ",
            "That join message is too short.",
        ),
    ] {
        let said = bot.reply(command).await;
        assert!(said.starts_with(reply), "{command:?}: {said}");
    }
    assert_eq!(bot.welcome().await, "");
    let sent = bot.send("/xesetmessage Hey %ACTURL", json!({})).await;
    assert_eq!(sent.last().unwrap().0, SET);
}

#[tokio::test]
async fn a_preview_telegram_refuses_is_not_saved_and_the_reason_is_given() {
    let bot = Bot::new().await;
    bot.telegram.lock().unwrap().refuse = Some("<friend>");
    let sent = bot
        .send("/xesetmessage Hi <friend>: %ACTURL", json!({}))
        .await;
    assert_eq!(
        sent[1].0,
        "Telegram rejected that message, so the join message was not changed: \
         can't parse entities"
    );
    assert_eq!(bot.welcome().await, "");
}

#[tokio::test]
async fn a_preview_with_no_answer_is_not_saved() {
    let bot = Bot::new().await;
    bot.telegram.lock().unwrap().garble = Some("verify.example.org");
    let sent = bot.send("/xesetmessage A welcome %ACTURL", json!({})).await;
    assert!(sent[1].0.contains("ran into an error"), "{sent:?}");
    assert_eq!(bot.welcome().await, "");
}

#[tokio::test]
async fn a_failed_save_is_not_confirmed() {
    let bot = Bot::new().await;
    bot.services.groups.get(GROUP).await.unwrap();
    let pool = raw_pool(&bot.settings).await;
    pool.execute("ALTER TABLE configs RENAME TO configs_gone")
        .await
        .unwrap();
    // The settings used for this message were read before the table went.
    let sent = bot.send("/xesetmessage A welcome %ACTURL", json!({})).await;
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert!(sent[1].0.contains("couldn't save"), "{sent:?}");
}
