//! A join gets a welcome with its own link, and a record. Telegram is a fake that can refuse
//! messages; the database is real.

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
use xeb::store::{GroupId, NumberSetting, TextSetting, UserId, Verification};
use xeb::telegram::{Client, Message, User};

const GROUP: GroupId = GroupId(-1009999);
const ENDPOINT: &str = "https://verify.example.org/?actid=%s";

#[derive(Clone)]
struct Sent {
    text: String,
    html: bool,
    accepted: Option<i64>,
}

#[derive(Default)]
struct Telegram {
    sent: Vec<Sent>,
    refuse: Option<Refuse>,
}

type Refuse = Box<dyn Fn(&str, bool) -> bool + Send>;

async fn answer(State(telegram): State<Arc<Mutex<Telegram>>>, uri: Uri, body: Bytes) -> String {
    assert!(uri.path().ends_with("/sendMessage"), "{}", uri.path());
    let field = |name: &str| {
        form_urlencoded::parse(&body)
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.into_owned())
    };
    let (text, html) = (field("text").unwrap(), field("parse_mode").is_some());
    let mut telegram = telegram.lock().unwrap();
    if telegram.refuse.as_ref().is_some_and(|no| no(&text, html)) {
        telegram.sent.push(Sent {
            text,
            html,
            accepted: None,
        });
        return json!({"ok": false, "error_code": 400, "description": "no"}).to_string();
    }
    let id = 1000 + i64::try_from(telegram.sent.len()).unwrap();
    telegram.sent.push(Sent {
        text,
        html,
        accepted: Some(id),
    });
    json!({"ok": true, "result": {"message_id": id, "chat": {"id": GROUP.0}}}).to_string()
}

struct Bot {
    router: Router,
    services: Services,
    telegram: Arc<Mutex<Telegram>>,
}

impl Bot {
    async fn new() -> Bot {
        let telegram = Arc::new(Mutex::new(Telegram::default()));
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
        let me: User =
            serde_json::from_value(json!({"id": 1, "is_bot": true, "username": "TestBot"}))
                .unwrap();
        let mut hooks = Hooks::default();
        xeb::verification::add(&mut hooks, ENDPOINT);
        Bot {
            router: Router::new(hooks, services.clone(), me),
            services,
            telegram,
        }
    }

    fn refuse(&self, no: impl Fn(&str, bool) -> bool + Send + 'static) {
        self.telegram.lock().unwrap().refuse = Some(Box::new(no));
    }

    async fn welcome_text(&self, template: &str) {
        self.services.groups.get(GROUP).await.unwrap();
        self.services
            .groups
            .set_text(GROUP, TextSetting::VerifyAsk, template)
            .await
            .unwrap();
    }

    /// The members join in one message; returns what was sent.
    async fn join(&self, members: &[Value]) -> Vec<Sent> {
        self.telegram.lock().unwrap().sent.clear();
        let message: Message = serde_json::from_value(json!({
            "message_id": 55, "chat": {"id": GROUP.0},
            "from": members[0], "new_chat_members": members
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
        self.telegram.lock().unwrap().sent.clone()
    }

    async fn record(&self, user: i64) -> Option<Verification> {
        self.services
            .store
            .latest_verification(UserId(user), GROUP)
            .await
            .unwrap()
    }
}

fn alice() -> Value {
    json!({"id": 21520579, "first_name": "Alice"})
}

fn named(name: &str) -> Value {
    json!({"id": 21520579, "first_name": name})
}

const MARKUP: &str = "<b>Eve</b> & co";
const ESCAPED: &str = "&lt;b&gt;Eve&lt;/b&gt; &amp; co";

fn link_in(text: &str) -> String {
    let start = text.find("?actid=").expect(text) + "?actid=".len();
    text[start..]
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect()
}

#[tokio::test]
async fn a_join_gets_the_built_in_welcome_and_a_record() {
    let bot = Bot::new().await;
    let sent = bot.join(&[alice()]).await;
    assert_eq!(sent.len(), 1);
    assert!(sent[0].html);
    assert!(
        sent[0].text.starts_with("Welcome Alice, to the chat!"),
        "{}",
        sent[0].text
    );
    assert!(sent[0].text.contains("30 minutes"), "{}", sent[0].text);
    let link = link_in(&sent[0].text);
    assert!(
        link.len() == 32 && link.chars().all(|c| c.is_ascii_hexdigit()),
        "{link}"
    );
    let record = bot
        .services
        .store
        .verification_by_challenge(&link)
        .await
        .unwrap()
        .expect("no record for the link");
    assert_eq!(record.user, UserId(21520579));
    assert_eq!(record.group_id, GROUP);
    assert_eq!(record.expires_at - record.created_at, 30 * 60);
    assert_eq!(record.message_id, sent[0].accepted);
    assert_eq!(record.join_message_id, Some(55));
    assert!(!record.verified && !record.muted);
}

#[tokio::test]
async fn the_groups_own_welcome_is_filled_and_the_name_escaped() {
    let bot = Bot::new().await;
    bot.welcome_text("<i>Hi</i> %NAME, %DURATION min: %ACTURL")
        .await;
    bot.services
        .groups
        .set_number(GROUP, NumberSetting::VerifyDelay, 7)
        .await
        .unwrap();
    let sent = bot.join(&[named(MARKUP)]).await;
    assert!(
        sent[0].text.starts_with(&format!(
            "<i>Hi</i> {ESCAPED}, 7 min: https://verify.example.org/?actid="
        )),
        "{}",
        sent[0].text
    );
    let record = bot.record(21520579).await.unwrap();
    assert_eq!(record.expires_at - record.created_at, 7 * 60);
}

#[tokio::test]
async fn a_name_is_escaped_in_the_built_in_welcome_and_a_username_is_used() {
    let bot = Bot::new().await;
    let sent = bot.join(&[named(MARKUP)]).await;
    assert!(
        sent[0].text.starts_with(&format!("Welcome {ESCAPED},")),
        "{}",
        sent[0].text
    );
    let sent = bot
        .join(&[json!({"id": 2, "first_name": "A", "username": "al_a"})])
        .await;
    assert!(
        sent[0].text.starts_with("Welcome @al_a,"),
        "{}",
        sent[0].text
    );
}

#[tokio::test]
async fn a_welcome_of_ten_characters_or_fewer_is_not_used() {
    let bot = Bot::new().await;
    bot.welcome_text("1234567890").await;
    assert!(bot.join(&[alice()]).await[0].text.starts_with("Welcome"));
    bot.welcome_text("12345678901").await;
    assert_eq!(bot.join(&[alice()]).await[0].text, "12345678901");
}

#[tokio::test]
async fn refused_formatting_is_sent_as_plain_text_with_the_name_unchanged() {
    let bot = Bot::new().await;
    bot.welcome_text("<friend> %NAME at %ACTURL").await;
    bot.refuse(|_, html| html);
    let sent = bot.join(&[named(MARKUP)]).await;
    assert_eq!(sent.len(), 2);
    assert!(!sent[1].html);
    assert!(
        sent[1].text.starts_with(&format!("<friend> {MARKUP} at ")),
        "{}",
        sent[1].text
    );
    assert_eq!(
        bot.record(21520579).await.unwrap().message_id,
        sent[1].accepted
    );
}

#[tokio::test]
async fn a_welcome_telegram_will_not_take_falls_back_to_the_built_in_one() {
    let bot = Bot::new().await;
    bot.welcome_text("UNSENDABLE %ACTURL").await;
    bot.refuse(|text, _| text.contains("UNSENDABLE"));
    let sent = bot.join(&[alice()]).await;
    let kinds: Vec<(bool, bool)> = sent
        .iter()
        .map(|s| (s.html, s.accepted.is_some()))
        .collect();
    assert_eq!(kinds, [(true, false), (false, false), (true, true)]);
    assert!(sent[2].text.starts_with("Welcome Alice"));
    // The link in what was delivered is the one saved.
    let found = bot
        .services
        .store
        .verification_by_challenge(&link_in(&sent[2].text))
        .await
        .unwrap();
    assert!(found.is_some());
}

#[tokio::test]
async fn nothing_delivered_means_no_record() {
    let bot = Bot::new().await;
    bot.refuse(|_, _| true);
    let sent = bot.join(&[alice()]).await;
    assert_eq!(sent.len(), 2, "no error line either");
    assert!(bot.record(21520579).await.is_none());
}

#[tokio::test]
async fn rejoining_replaces_the_record_with_a_new_link() {
    let bot = Bot::new().await;
    let first = link_in(&bot.join(&[alice()]).await[0].text);
    let second = link_in(&bot.join(&[alice()]).await[0].text);
    assert_ne!(first, second);
    let store = &bot.services.store;
    assert!(
        store
            .verification_by_challenge(&first)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(store.unfinished_verifications().await.unwrap().len(), 1);
}

#[tokio::test]
async fn each_member_added_together_gets_their_own_record() {
    let bot = Bot::new().await;
    let sent = bot
        .join(&[
            alice(),
            json!({"id": 2, "first_name": "Bob"}),
            json!({"id": 3, "is_bot": true, "first_name": "Helper"}),
        ])
        .await;
    assert_eq!(sent.len(), 2);
    assert_ne!(link_in(&sent[0].text), link_in(&sent[1].text));
    assert!(bot.record(2).await.is_some());
    assert!(bot.record(3).await.is_none());
}

#[tokio::test]
async fn the_welcome_is_in_the_groups_language() {
    let bot = Bot::new().await;
    bot.services.groups.get(GROUP).await.unwrap();
    bot.services
        .groups
        .set_text(GROUP, TextSetting::Language, "de")
        .await
        .unwrap();
    let sent = bot.join(&[alice()]).await;
    assert!(
        sent[0].text.contains("verifizieren: https://"),
        "{}",
        sent[0].text
    );
}
