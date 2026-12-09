//! The moderation commands, sent through the router by an admin. The database is real.

mod common;

use std::sync::{Arc, Mutex};

use axum::Router as Web;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::Uri;
use common::{migrated_store_and_settings, raw_pool};
use serde_json::json;
use sqlx::Executor;
use tokio::net::TcpListener;
use xeb::bot::{Handler, Hooks, Incoming, Router, Services};
use xeb::config::Settings;
use xeb::crypto::Secret;
use xeb::settings::Groups;
use xeb::store::{GroupId, GroupSettings};
use xeb::telegram::{Client, Message};

const GROUP: GroupId = GroupId(-1009999);
const NAMES: [&str; 10] = [
    "attackmode",
    "phraseban",
    "kicknohandle",
    "kicknoicons",
    "kickblacklisted",
    "kickunverifiedmedia",
    "verifyannounce",
    "verifymute",
    "mediadelay",
    "dontdeletejoinmessage",
];

type Sent = Arc<Mutex<Vec<String>>>;

async fn answer(State(sent): State<Sent>, uri: Uri, body: Bytes) -> String {
    if uri.path().ends_with("/getChatMember") {
        return json!({"ok": true, "result": {"status": "creator"}}).to_string();
    }
    assert!(uri.path().ends_with("/sendMessage"), "{}", uri.path());
    let text = form_urlencoded::parse(&body)
        .find(|(name, _)| name == "text")
        .map(|(_, value)| value.into_owned());
    sent.lock().unwrap().push(text.unwrap());
    json!({"ok": true, "result": {"message_id": 900, "chat": {"id": GROUP.0}}}).to_string()
}

struct Bot {
    router: Router,
    services: Services,
    settings: Settings,
    sent: Sent,
}

impl Bot {
    async fn new() -> Bot {
        let sent = Sent::default();
        let app = Web::new().fallback(answer).with_state(sent.clone());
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
        xeb::moderation::add(&mut hooks, Default::default());
        Bot {
            router: Router::new(hooks, services.clone(), me),
            services,
            settings,
            sent,
        }
    }

    async fn group(&self) -> Arc<GroupSettings> {
        self.services.groups.get(GROUP).await.unwrap()
    }

    /// The one reply to a command.
    async fn reply(&self, text: &str) -> String {
        let message: Message = serde_json::from_value(json!({
            "message_id": 55, "chat": {"id": GROUP.0},
            "from": {"id": 21520579, "first_name": "Ada"}, "text": text
        }))
        .unwrap();
        self.router
            .handle(Incoming {
                update_id: 1,
                message,
                settings: self.group().await,
            })
            .await;
        let mut sent = std::mem::take(&mut *self.sent.lock().unwrap());
        assert_eq!(sent.len(), 1, "{sent:?}");
        sent.remove(0)
    }

    /// The switches in the order of `NAMES`.
    async fn switches(&self) -> [bool; 10] {
        let s = self.group().await;
        [
            s.attackmode,
            s.phraseban,
            s.kicknohandle,
            s.kicknoicons,
            s.kickblacklisted,
            s.kickunverifiedmedia,
            s.verifyannounce,
            s.verifymute,
            s.mediadelay,
            s.dontdeletejoinmessage,
        ]
    }
}

#[tokio::test]
async fn each_name_switches_its_own_setting_and_no_other() {
    let bot = Bot::new().await;
    for (index, name) in NAMES.iter().enumerate() {
        let before = bot.switches().await;
        for (command, on, said) in [
            ("/xenablefilter", true, "enabled"),
            ("/xdisablefilter", false, "disabled"),
        ] {
            assert_eq!(
                bot.reply(&format!("{command} {}", name.to_uppercase()))
                    .await,
                format!("Successfully {said} the feature '{name}'.")
            );
            let mut expected = before;
            expected[index] = on;
            assert_eq!(bot.switches().await, expected, "{command} {name}");
        }
    }
}

#[tokio::test]
async fn other_names_and_no_name_change_nothing() {
    let bot = Bot::new().await;
    let before = bot.switches().await;
    for command in ["/xenablefilter", "/xdisablefilter"] {
        assert!(bot.reply(command).await.starts_with("Invalid arguments."));
        for name in ["smartdetect", "nonsense"] {
            assert_eq!(
                bot.reply(&format!("{command} {name}")).await,
                format!("The feature '{name}' doesn't exist.")
            );
        }
    }
    assert_eq!(bot.switches().await, before);
}

#[tokio::test]
async fn attack_mode_has_its_own_commands() {
    let bot = Bot::new().await;
    let on = bot.reply("/xeattackenable").await;
    assert!(on.starts_with("Attack mode ENABLED."), "{on}");
    assert!(bot.group().await.attackmode);
    let off = bot.reply("/xeattackdisable").await;
    assert!(off.starts_with("Attack mode DISABLED."), "{off}");
    assert!(!bot.group().await.attackmode);
}

#[tokio::test]
async fn a_switch_that_cannot_be_saved_is_not_confirmed() {
    let bot = Bot::new().await;
    let before = bot.switches().await;
    let pool = raw_pool(&bot.settings).await;
    pool.execute(
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS \
         $$ BEGIN RAISE EXCEPTION 'test refusal'; END $$; \
         CREATE TRIGGER refuse BEFORE UPDATE ON configs FOR EACH ROW EXECUTE FUNCTION refuse()",
    )
    .await
    .unwrap();
    for command in [
        "/xenablefilter phraseban",
        "/xdisablefilter verifyannounce",
        "/xeattackenable",
        "/xeattackdisable",
    ] {
        let reply = bot.reply(command).await;
        assert!(reply.contains("couldn't save"), "{command}: {reply}");
    }
    assert_eq!(bot.switches().await, before);
}

#[tokio::test]
async fn the_media_time_is_a_whole_number_of_hours_from_nothing() {
    let bot = Bot::new().await;
    assert!(bot.reply("/xesetmediatime").await.starts_with("Invalid"));
    for bad in ["-1", "1.5", "later"] {
        assert_eq!(
            bot.reply(&format!("/xesetmediatime {bad}")).await,
            format!("I couldn't understand the value {bad}, it should be a number.")
        );
    }
    assert_eq!(bot.group().await.mediadelaytime, 30);
    assert_eq!(
        bot.reply("/xesetmediatime 0").await,
        "Successfully changed the media delay to 0 hours."
    );
    assert_eq!(bot.group().await.mediadelaytime, 0);
}

#[tokio::test]
async fn the_language_is_one_there_is_and_is_confirmed_in_it() {
    let bot = Bot::new().await;
    assert!(bot.reply("/xesetlang").await.starts_with("Invalid"));
    assert_eq!(
        bot.reply("/xesetlang XX").await,
        "Sorry, I don't support the language 'xx' yet."
    );
    assert_eq!(bot.group().await.language, "en");
    let reply = bot.reply("/xesetlang DE").await;
    assert!(reply.contains("Deutsch"), "{reply}");
    assert_eq!(bot.group().await.language, "de");
}

#[tokio::test]
async fn invalidating_reads_the_settings_again() {
    let bot = Bot::new().await;
    assert_eq!(bot.group().await.verifydelay, 30);
    let pool = raw_pool(&bot.settings).await;
    pool.execute("UPDATE configs SET verifydelay = 5")
        .await
        .unwrap();
    assert_eq!(bot.group().await.verifydelay, 30);
    assert!(bot.reply("/xeinvalidate").await.starts_with("DEVEL01:"));
    assert_eq!(bot.group().await.verifydelay, 5);
}
