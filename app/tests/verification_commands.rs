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
use xeb::store::GroupId;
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
