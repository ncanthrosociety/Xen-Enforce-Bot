//! Who is listened to, what counts as a command, and who may run one.

mod common;

use std::sync::{Arc, Mutex};

use axum::Router as Web;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::Uri;
use common::migrated_store;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use xeb::bot::commands::{self, Invocation};
use xeb::bot::{
    Command, Context, Flow, Handler, Hooks, Incoming, JoinHandler, MessageHandler, Router,
    Services, Task,
};
use xeb::crypto::Secret;
use xeb::settings::Groups;
use xeb::store::{GroupId, TextSetting};
use xeb::telegram::{Client, Message, User};

const GROUP: i64 = -1009999;
const ME: i64 = 1;

#[derive(Default)]
struct Telegram {
    sent: Vec<String>,
    admin_checks: usize,
    /// What getChatMember says; none refuses it.
    status: Option<&'static str>,
}

async fn answer(State(telegram): State<Arc<Mutex<Telegram>>>, uri: Uri, body: Bytes) -> String {
    let mut telegram = telegram.lock().unwrap();
    let text = form_urlencoded::parse(&body)
        .find(|(n, _)| n == "text")
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default();
    let result = if uri.path().ends_with("/getChatMember") {
        telegram.admin_checks += 1;
        match telegram.status {
            Some(status) => json!({"status": status}),
            None => {
                return json!({"ok": false, "error_code": 400, "description": "user not found"})
                    .to_string();
            }
        }
    } else {
        telegram.sent.push(text);
        json!({"message_id": 9, "chat": {"id": GROUP}})
    };
    json!({"ok": true, "result": result}).to_string()
}

type Events = Arc<Mutex<Vec<String>>>;

struct Record {
    label: &'static str,
    events: Events,
    outcome: Flow,
    fails: bool,
}

impl Record {
    fn outcome(&self, detail: &str) -> Result<Flow, xeb::bot::HandlerError> {
        self.events
            .lock()
            .unwrap()
            .push(format!("{}{detail}", self.label));
        if self.fails {
            return Err("broken".into());
        }
        Ok(self.outcome)
    }
}

impl JoinHandler for Record {
    fn name(&self) -> &'static str {
        self.label
    }
    fn joined<'a>(&'a self, _: &'a Context<'a>, member: &'a User) -> Task<'a, Flow> {
        Box::pin(async move { self.outcome(&format!(" {}", member.first_name)) })
    }
}

impl MessageHandler for Record {
    fn name(&self) -> &'static str {
        self.label
    }
    fn message<'a>(&'a self, _: &'a Context<'a>) -> Task<'a, Flow> {
        Box::pin(async move { self.outcome("") })
    }
}

struct Echo(Events);

impl Command for Echo {
    fn name(&self) -> &'static str {
        "/xeecho"
    }
    fn run<'a>(&'a self, _: &'a Context<'a>, command: &'a Invocation<'a>) -> Task<'a, ()> {
        Box::pin(async move {
            self.0
                .lock()
                .unwrap()
                .push(format!("command {:?} {:?}", command.words, command.rest));
            Ok(())
        })
    }
}

fn record(events: &Events, label: &'static str) -> Record {
    Record {
        label,
        events: events.clone(),
        outcome: Flow::Continue,
        fails: false,
    }
}

fn usual_hooks(events: &Events) -> Hooks {
    let mut hooks = Hooks::default();
    hooks.command(Echo(events.clone()));
    hooks.on_join(record(events, "join"));
    hooks.on_message(record(events, "message"));
    hooks.on_any_message(record(events, "raw"));
    hooks
}

struct Bot {
    router: Router,
    telegram: Arc<Mutex<Telegram>>,
    events: Events,
    groups: Groups,
}

impl Bot {
    async fn new() -> Bot {
        let events = Events::default();
        let hooks = usual_hooks(&events);
        Bot::with(hooks, events).await
    }

    async fn with(hooks: Hooks, events: Events) -> Bot {
        let telegram = Arc::new(Mutex::new(Telegram {
            status: Some("administrator"),
            ..Telegram::default()
        }));
        let app = Web::new().fallback(answer).with_state(telegram.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        let store = migrated_store().await;
        let groups = Groups::new(store.clone());
        let services = Services {
            client: Client::new(Some(&base), Secret::new("1:t")).unwrap(),
            store,
            groups: groups.clone(),
        };
        let me: User = serde_json::from_value(
            json!({"id": ME, "is_bot": true, "first_name": "Test", "username": "TestBot"}),
        )
        .unwrap();
        Bot {
            router: Router::new(hooks, services, me),
            telegram,
            events,
            groups,
        }
    }

    /// Handles one message and returns what the handlers did.
    async fn receive(&self, content: Value) -> Vec<String> {
        self.events.lock().unwrap().clear();
        let message: Message = serde_json::from_value(content).unwrap();
        let settings = self.groups.get(GroupId(GROUP)).await.unwrap();
        self.router
            .handle(Incoming {
                update_id: 1,
                message,
                settings,
            })
            .await;
        self.events.lock().unwrap().clone()
    }

    fn sent(&self) -> Vec<String> {
        std::mem::take(&mut self.telegram.lock().unwrap().sent)
    }
}

fn person(text: &str) -> Value {
    json!({"message_id": 5, "chat": {"id": GROUP},
        "from": {"id": 21520579, "is_bot": false, "first_name": "Alice"}, "text": text})
}

fn anonymous_admin(text: &str) -> Value {
    json!({"message_id": 5, "chat": {"id": GROUP}, "sender_chat": {"id": GROUP},
        "from": {"id": 1087968824, "is_bot": true, "first_name": "Group"}, "text": text})
}

fn other_bot(text: &str) -> Value {
    json!({"message_id": 5, "chat": {"id": GROUP},
        "from": {"id": 42, "is_bot": true, "first_name": "Other"}, "text": text})
}

fn channel(text: &str) -> Value {
    json!({"message_id": 5, "chat": {"id": GROUP}, "sender_chat": {"id": -100777},
        "from": {"id": 136817688, "is_bot": true, "first_name": "Channel"}, "text": text})
}

fn adding(mut content: Value, names: &[(&str, i64, bool)]) -> Value {
    content.as_object_mut().unwrap().remove("text");
    content["new_chat_members"] = names
        .iter()
        .map(|(name, id, bot)| json!({"id": id, "is_bot": bot, "first_name": name}))
        .collect();
    content
}

const COMMAND_RAN: &str = r#"command ["a"] "a""#;

#[test]
fn the_first_word_is_the_command_whatever_whitespace_follows() {
    for text in [
        "/xeecho a b",
        "/xeecho\na b",
        "/xeecho\ta  b",
        "  \n/xeecho \r\n a\nb",
        "/xeecho\u{a0}a b",
    ] {
        let read = commands::read(text, "TestBot").unwrap();
        assert_eq!(read.name, "/xeecho", "{text:?}");
        assert_eq!(read.words, ["a", "b"], "{text:?}");
    }
    let read = commands::read("/xeecho\n\nline one\n  line two %ACTURL\n", "TestBot").unwrap();
    assert_eq!(read.rest, "line one\n  line two %ACTURL\n");
    assert_eq!(commands::read("   ", "TestBot"), None);
    assert_eq!(commands::read("/xeecho", "TestBot").unwrap().rest, "");
}

#[test]
fn only_this_bots_name_is_taken_off_in_any_letter_case() {
    let name = |text: &str| commands::read(text, "TestBot").unwrap().name.to_string();
    for text in ["/xeecho@TestBot", "/xeecho@testbot", "/xeecho@TESTBOT x"] {
        assert_eq!(name(text), "/xeecho", "{text}");
    }
    assert_eq!(name("/xeecho@OtherBot"), "/xeecho@OtherBot");
    assert_eq!(name("/xeecho@TestBotty"), "/xeecho@TestBotty");
    assert_eq!(name("/XeEcho"), "/XeEcho");
    assert_eq!(commands::read("/a@", "").unwrap().name, "/a@");
}

#[tokio::test]
async fn a_persons_message_goes_to_the_command_then_the_handlers() {
    let bot = Bot::new().await;
    assert_eq!(
        bot.receive(person("/xeecho a")).await,
        [COMMAND_RAN, "message", "raw"]
    );
    assert_eq!(bot.receive(person("hello")).await, ["message", "raw"]);
    let mut without_text = person("");
    without_text.as_object_mut().unwrap().remove("text");
    assert_eq!(bot.receive(without_text).await, ["raw"]);
    assert_eq!(
        bot.receive(adding(person(""), &[("Bob", 7, false)])).await,
        ["join Bob", "raw"]
    );
}

#[tokio::test]
async fn an_anonymous_admin_adds_members_and_runs_commands_without_being_asked_about() {
    let bot = Bot::new().await;
    bot.telegram.lock().unwrap().status = None;
    assert_eq!(
        bot.receive(anonymous_admin("/xeecho a")).await,
        [COMMAND_RAN]
    );
    assert_eq!(bot.telegram.lock().unwrap().admin_checks, 0);
    assert_eq!(
        bot.receive(adding(anonymous_admin(""), &[("Bob", 7, false)]))
            .await,
        ["join Bob"]
    );
}

#[tokio::test]
async fn other_bots_and_channels_are_heard_only_for_the_members_they_add() {
    let bot = Bot::new().await;
    let mut nobody = person("/xeecho a");
    nobody.as_object_mut().unwrap().remove("from");
    for sender in [other_bot("/xeecho a"), channel("/xeecho a"), nobody] {
        assert!(bot.receive(sender.clone()).await.is_empty(), "{sender}");
        assert_eq!(
            bot.receive(adding(sender, &[("Bob", 7, false)])).await,
            ["join Bob"]
        );
    }
    assert!(bot.sent().is_empty());
    assert_eq!(bot.telegram.lock().unwrap().admin_checks, 0);
}

#[tokio::test]
async fn added_bots_are_not_challenged_and_the_bot_introduces_itself() {
    let bot = Bot::new().await;
    let events = bot
        .receive(adding(
            person(""),
            &[("Test", ME, true), ("Robot", 43, true), ("Bob", 7, false)],
        ))
        .await;
    assert_eq!(events, ["join Bob", "raw"]);
    let sent = bot.sent();
    assert_eq!(sent.len(), 1, "{sent:?}");
    for part in [
        "Xen Enforce Bot v",
        "Noodle Dragon",
        "`English`",
        "contact@ncanthrosociety.com",
        "\n\nWelcome to Xen Enforce bot!",
    ] {
        assert!(sent[0].contains(part), "{part}: {}", sent[0]);
    }
}

#[tokio::test]
async fn only_administrators_run_commands() {
    let bot = Bot::new().await;
    for status in ["creator", "administrator"] {
        bot.telegram.lock().unwrap().status = Some(status);
        assert_eq!(
            bot.receive(person("/xeecho a")).await,
            [COMMAND_RAN, "message", "raw"]
        );
    }
    assert!(bot.sent().is_empty());
    bot.telegram.lock().unwrap().status = Some("member");
    assert_eq!(bot.receive(person("/xeecho a")).await, ["message", "raw"]);
    assert_eq!(
        bot.sent(),
        ["Sorry, you don't have permission to perform that action."]
    );
}

#[tokio::test]
async fn the_refusal_is_in_the_groups_language() {
    let bot = Bot::new().await;
    bot.groups.get(GroupId(GROUP)).await.unwrap();
    bot.groups
        .set_text(GroupId(GROUP), TextSetting::Language, "de")
        .await
        .unwrap();
    bot.telegram.lock().unwrap().status = Some("member");
    bot.receive(person("/xeecho")).await;
    let sent = bot.sent();
    assert!(sent[0].starts_with("Entschuldige"), "{sent:?}");
}

#[tokio::test]
async fn when_telegram_cannot_say_nothing_runs() {
    let bot = Bot::new().await;
    bot.telegram.lock().unwrap().status = None;
    assert_eq!(bot.receive(person("/xeecho a")).await, ["message", "raw"]);
    assert!(bot.sent().is_empty());
    assert_eq!(bot.telegram.lock().unwrap().admin_checks, 1);
}

#[tokio::test]
async fn unknown_commands_and_other_bots_commands_are_ignored() {
    let bot = Bot::new().await;
    bot.telegram.lock().unwrap().status = Some("member");
    for text in ["/xenothing", "/xeecho@OtherBot a", "say /xeecho", "/XEECHO"] {
        assert_eq!(
            bot.receive(person(text)).await,
            ["message", "raw"],
            "{text}"
        );
    }
    assert!(bot.sent().is_empty());
    assert_eq!(bot.telegram.lock().unwrap().admin_checks, 0);
}

#[tokio::test]
async fn a_handler_can_stop_those_after_it_and_a_failing_one_does_not() {
    let events = Events::default();
    let mut hooks = Hooks::default();
    let mut broken = record(&events, "broken");
    broken.fails = true;
    let mut stop = record(&events, "stop");
    stop.outcome = Flow::Stop;
    hooks.on_join(broken);
    hooks.on_join(stop);
    hooks.on_join(record(&events, "never"));
    let mut stop = record(&events, "stop message");
    stop.outcome = Flow::Stop;
    hooks.on_message(stop);
    hooks.on_message(record(&events, "never"));
    hooks.on_any_message(record(&events, "raw"));
    let bot = Bot::with(hooks, events).await;
    assert_eq!(
        bot.receive(adding(person(""), &[("Bob", 7, false), ("Cat", 8, false)]))
            .await,
        ["broken Bob", "stop Bob", "broken Cat", "stop Cat", "raw"]
    );
    assert_eq!(bot.receive(person("hi")).await, ["stop message", "raw"]);
}

/// Panics when its member or message is handled.
struct Explodes(Events);

impl JoinHandler for Explodes {
    fn name(&self) -> &'static str {
        "explodes"
    }
    fn joined<'a>(&'a self, _: &'a Context<'a>, _: &'a User) -> Task<'a, Flow> {
        self.0.lock().unwrap().push("explodes".into());
        // Before there is even a task to run.
        panic!("boom")
    }
}

impl MessageHandler for Explodes {
    fn name(&self) -> &'static str {
        "explodes"
    }
    fn message<'a>(&'a self, _: &'a Context<'a>) -> Task<'a, Flow> {
        Box::pin(async move {
            tokio::task::yield_now().await;
            self.0.lock().unwrap().push("explodes".into());
            panic!("boom")
        })
    }
}

#[tokio::test]
async fn a_panic_in_one_handler_leaves_the_others_to_run() {
    let events = Events::default();
    let mut hooks = Hooks::default();
    hooks.on_join(Explodes(events.clone()));
    hooks.on_join(record(&events, "join"));
    hooks.on_message(Explodes(events.clone()));
    hooks.on_message(record(&events, "message"));
    let bot = Bot::with(hooks, events).await;
    assert_eq!(
        bot.receive(adding(person(""), &[("Bob", 7, false)])).await,
        ["explodes", "join Bob"]
    );
    let sent = bot.sent();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(sent[0].starts_with("I ran into an error"), "{sent:?}");
    assert_eq!(bot.receive(person("hi")).await, ["explodes", "message"]);
    assert!(bot.sent().is_empty());
}
