//! What the timed check does for a member whose time ran out. The time is given, not waited
//! for, and Telegram is a fake that can refuse, be out of order, or be slow.

mod common;

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::Router as Web;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::Uri;
use common::{migrated_store_and_settings, raw_pool};
use serde_json::{Value, json};
use sqlx::Executor;
use tokio::net::TcpListener;
use xeb::bot::Services;
use xeb::config::Settings;
use xeb::crypto::Secret;
use xeb::settings::Groups;
use xeb::shutdown::Shutdown;
use xeb::store::{Flag, GroupId, NewVerification, Store, UserId};
use xeb::telegram::Client;
use xeb::verification::check::check;

const GROUP: GroupId = GroupId(-1009999);
const ALICE: UserId = UserId(21520579);
const BOB: UserId = UserId(777_777_001);
const NOW: i64 = 1_800_000_000;
const NAME: &str = "<b>Eve</b>";

#[derive(Clone, Copy, PartialEq)]
enum Answer {
    Ok,
    Refused,
    /// Telegram has trouble of its own.
    Down,
}

#[derive(Default)]
struct Telegram {
    calls: Vec<String>,
    /// How these methods are answered; others succeed.
    answers: Vec<(&'static str, Answer)>,
    /// Verified with this link as the member's name is asked for.
    verifies_meanwhile: Option<(Store, String)>,
    ban_takes: Duration,
    next_id: i64,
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
        "deleteMessage" => field("message_id"),
        "getChatMember" => field("user_id"),
        "sendMessage" => format!("{}{}", field("parse_mode"), field("text")),
        "banChatMember" => {
            let until: i64 = field("until_date").parse().unwrap_or(0);
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs();
            match until {
                0 => "for good".into(),
                _ if (115..=125).contains(&(until - i64::try_from(now).unwrap())) => {
                    "2 minutes".into()
                }
                _ => format!("until {until}"),
            }
        }
        _ => String::new(),
    };
    let (how, meanwhile, slow) = {
        let mut t = telegram.lock().unwrap();
        t.calls.push(format!("{method} {detail}"));
        t.next_id += 1;
        let how = t
            .answers
            .iter()
            .find(|(m, _)| *m == method)
            .map_or(Answer::Ok, |(_, a)| *a);
        let meanwhile = if method == "getChatMember" {
            t.verifies_meanwhile.take()
        } else {
            None
        };
        let slow = if method == "banChatMember" {
            t.ban_takes
        } else {
            Duration::ZERO
        };
        (how, meanwhile, slow)
    };
    if let Some((store, link)) = meanwhile {
        assert!(store.mark_verified(&link, NOW).await.unwrap());
    }
    tokio::time::sleep(slow).await;
    let next = telegram.lock().unwrap().next_id;
    match how {
        Answer::Refused => {
            return json!({"ok": false, "error_code": 400, "description": "not enough rights"})
                .to_string();
        }
        Answer::Down => {
            return json!({"ok": false, "error_code": 502, "description": "Bad Gateway"})
                .to_string();
        }
        Answer::Ok => {}
    }
    let result: Value = match method.as_str() {
        "getChatMember" => json!({"status": "member", "user": {"id": 1, "first_name": NAME}}),
        "sendMessage" => json!({"message_id": 900 + next, "chat": {"id": GROUP.0}}),
        _ => json!(true),
    };
    json!({"ok": true, "result": result}).to_string()
}

struct Bot {
    services: Services,
    settings: Settings,
    telegram: Shared,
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
        services.groups.get(GROUP).await.unwrap();
        Bot {
            services,
            settings,
            telegram,
        }
    }

    /// A member challenged, with a minute to verify. Returns the record and its link.
    async fn member(&self, user: UserId, welcome: i64) -> (i64, String) {
        let link = format!("link-{welcome}-{}-000000000000000000", user.0);
        let id = self
            .services
            .store
            .create_verification(&NewVerification {
                user,
                group: GROUP,
                challenge: &link,
                created_at: NOW,
                expires_at: NOW + 60,
                muted: false,
                message_id: Some(welcome),
                join_message_id: Some(welcome + 1),
            })
            .await
            .unwrap();
        (id, link)
    }

    /// Checks once the minute is up.
    async fn check(&self) -> Vec<String> {
        check(&self.services, &[], &Shutdown::default(), NOW + 61).await;
        std::mem::take(&mut self.telegram.lock().unwrap().calls)
    }

    fn answers(&self, answers: &[(&'static str, Answer)]) {
        self.telegram.lock().unwrap().answers = answers.to_vec();
    }

    async fn limit(&self, limit: Option<i32>) {
        self.services
            .groups
            .set_max_attempts(GROUP, limit)
            .await
            .unwrap();
    }

    /// (records, removals of Alice, failures of Alice)
    async fn stored(&self) -> (usize, usize, i32) {
        let store = &self.services.store;
        (
            store.unfinished_verifications().await.unwrap().len(),
            store.removals_for(ALICE, GROUP).await.unwrap().len(),
            store.failures(ALICE, GROUP).await.unwrap(),
        )
    }

    /// Alice is challenged, runs out of time, and this is how she was banned.
    async fn run_out(&self) -> String {
        self.member(ALICE, 10).await;
        let calls = self.check().await;
        calls
            .iter()
            .find_map(|c| c.strip_prefix("banChatMember "))
            .expect("no ban")
            .to_string()
    }
}

const TEMPORARY: &str = "sendMessage <b>Eve</b> was removed from the chat -- if they're not a bot, they can rejoin in two minutes.";
const FOR_GOOD: &str =
    "sendMessage <b>Eve</b> was removed from the chat because they failed to verify.";

#[tokio::test]
async fn the_member_is_removed_for_two_minutes_and_it_is_said_in_plain_text() {
    let bot = Bot::new().await;
    bot.member(ALICE, 10).await;
    assert_eq!(
        bot.check().await,
        [
            "getChatMember 21520579",
            "banChatMember 2 minutes",
            "deleteMessage 10",
            "deleteMessage 11",
            TEMPORARY
        ]
    );
    assert_eq!(bot.stored().await, (0, 1, 0));
    let removal = &bot.services.store.removals_for(ALICE, GROUP).await.unwrap()[0];
    assert_eq!(removal.cause, "VERIFYEXPIRE");
    assert_eq!(removal.user, ALICE);
    let queued = bot.services.store.due_cleanups(NOW + 92).await.unwrap();
    assert_eq!(queued.len(), 1);
}

#[tokio::test]
async fn a_member_with_time_left_is_untouched() {
    let bot = Bot::new().await;
    bot.member(ALICE, 10).await;
    check(&bot.services, &[], &Shutdown::default(), NOW + 60).await;
    assert!(bot.telegram.lock().unwrap().calls.is_empty());
}

#[tokio::test]
async fn the_limit_makes_the_last_removal_final_and_starts_the_count_afresh() {
    let bot = Bot::new().await;
    bot.limit(Some(3)).await;
    assert_eq!(bot.run_out().await, "2 minutes");
    assert_eq!(bot.run_out().await, "2 minutes");
    assert_eq!(bot.stored().await.2, 2);
    bot.member(ALICE, 10).await;
    let calls = bot.check().await;
    assert_eq!(calls[1], "banChatMember for good");
    assert_eq!(calls.last().unwrap(), FOR_GOOD);
    assert_eq!(bot.stored().await, (0, 3, 0));
    assert_eq!(bot.run_out().await, "2 minutes");
}

#[tokio::test]
async fn without_a_limit_nothing_is_counted() {
    let bot = Bot::new().await;
    assert_eq!(bot.run_out().await, "2 minutes");
    assert_eq!(bot.run_out().await, "2 minutes");
    assert_eq!(bot.stored().await, (0, 2, 0));
}

#[tokio::test]
async fn verifying_just_before_the_removal_saves_the_member() {
    let bot = Bot::new().await;
    let (id, link) = bot.member(ALICE, 10).await;
    bot.telegram.lock().unwrap().verifies_meanwhile = Some((bot.services.store.clone(), link));
    assert_eq!(bot.check().await, ["getChatMember 21520579"]);
    assert_eq!(bot.stored().await.1, 0);
    let record = bot.services.store.verification(id).await.unwrap().unwrap();
    assert!(record.verified);
}

#[tokio::test]
async fn a_page_submitted_while_the_ban_is_under_way_is_too_late() {
    let bot = Bot::new().await;
    let (_, link) = bot.member(ALICE, 10).await;
    bot.telegram.lock().unwrap().ban_takes = Duration::from_secs(1);
    let submit = async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        bot.services.store.mark_verified(&link, NOW).await.unwrap()
    };
    let (calls, verified) = tokio::join!(bot.check(), submit);
    assert!(calls.contains(&"banChatMember 2 minutes".to_string()));
    assert!(!verified, "a removed member was also marked verified");
}

#[tokio::test]
async fn while_telegram_cannot_be_asked_nothing_changes() {
    let bot = Bot::new().await;
    bot.limit(Some(2)).await;
    bot.member(ALICE, 10).await;
    for down in ["getChatMember", "banChatMember"] {
        bot.answers(&[(down, Answer::Down)]);
        let calls = bot.check().await;
        assert!(
            !calls.iter().any(|c| c.starts_with("deleteMessage")),
            "{calls:?}"
        );
        assert_eq!(bot.stored().await, (1, 0, 0), "{down}");
    }
    // Back again: removed once and counted once.
    bot.answers(&[]);
    assert!(bot.check().await.contains(&TEMPORARY.to_string()));
    assert_eq!(bot.stored().await, (0, 1, 1));
}

#[tokio::test]
async fn a_refused_ban_is_given_up_without_a_word_and_the_others_are_handled() {
    let bot = Bot::new().await;
    bot.answers(&[("banChatMember", Answer::Refused)]);
    bot.member(ALICE, 10).await;
    bot.member(BOB, 20).await;
    let calls = bot.check().await;
    let bans = calls.iter().filter(|c| c.starts_with("banChatMember"));
    assert_eq!(bans.count(), 2, "{calls:?}");
    assert!(calls.contains(&"deleteMessage 10".to_string()));
    assert!(!calls.iter().any(|c| c.starts_with("sendMessage")));
    assert_eq!(bot.stored().await.0, 0);
}

#[tokio::test]
async fn a_refused_ban_for_good_keeps_the_count() {
    let bot = Bot::new().await;
    bot.limit(Some(1)).await;
    bot.answers(&[("banChatMember", Answer::Refused)]);
    assert_eq!(bot.run_out().await, "for good");
    assert_eq!(bot.stored().await.2, 1);
    bot.answers(&[]);
    assert_eq!(bot.run_out().await, "for good");
    assert_eq!(bot.stored().await.2, 0);
}

#[tokio::test]
async fn a_refused_name_still_removes_but_says_nothing() {
    let bot = Bot::new().await;
    bot.answers(&[("getChatMember", Answer::Refused)]);
    bot.member(ALICE, 10).await;
    let calls = bot.check().await;
    assert!(calls.contains(&"banChatMember 2 minutes".to_string()));
    assert!(!calls.iter().any(|c| c.starts_with("sendMessage")));
}

#[tokio::test]
async fn a_group_can_turn_the_announcement_off() {
    let bot = Bot::new().await;
    bot.services
        .groups
        .set_flag(GROUP, Flag::VerifyAnnounce, false)
        .await
        .unwrap();
    bot.member(ALICE, 10).await;
    let calls = bot.check().await;
    assert_eq!(calls.last().unwrap(), "deleteMessage 11");
}

#[tokio::test]
async fn nobody_is_banned_while_the_settings_cannot_be_read() {
    let mut bot = Bot::new().await;
    // Nothing cached, so the settings have to be read.
    bot.services.groups = Groups::new(bot.services.store.clone());
    bot.member(ALICE, 10).await;
    let pool = raw_pool(&bot.settings).await;
    pool.execute("ALTER TABLE configs RENAME TO configs_gone")
        .await
        .unwrap();
    assert!(bot.check().await.is_empty());
    assert_eq!(bot.stored().await, (1, 0, 0));
    pool.execute("ALTER TABLE configs_gone RENAME TO configs")
        .await
        .unwrap();
    assert!(!bot.check().await.is_empty());
}
