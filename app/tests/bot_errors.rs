//! Errors and panics, in the real program. Run twice by ./tests/rust.sh: with the
//! `test-hooks` feature, which can make it fail on purpose, and without, which must not.

mod common;

use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::Uri;
use common::{free_address, new_database, program_env, run_migrate};
use serde_json::{Value, json};
use tokio::net::TcpListener;

const GROUP: i64 = -1009999;
const USER: i64 = 21520579;
const PRIVATE: &str = "private-words-3b9d1e7a";

#[derive(Default)]
struct Telegram {
    pending: Vec<Value>,
    sent: Vec<String>,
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
    let method = uri.path().rsplit('/').next().unwrap();
    let result = match method {
        "getMe" => json!({"id": 1, "is_bot": true, "first_name": "T", "username": "TestBot"}),
        "getChatMember" => json!({"status": "administrator"}),
        "sendMessage" => {
            telegram.lock().unwrap().sent.push(field("text"));
            json!({"message_id": 9, "chat": {"id": GROUP}})
        }
        "getUpdates" => {
            let offset: i64 = field("offset").parse().unwrap();
            let limit: usize = field("limit").parse().unwrap();
            let found: Vec<Value> = {
                let mut t = telegram.lock().unwrap();
                t.pending
                    .retain(|u| u["update_id"].as_i64().unwrap() >= offset);
                t.pending.iter().take(limit).cloned().collect()
            };
            if found.is_empty() && field("timeout") != "0" {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            json!(found)
        }
        _ => json!(true),
    };
    json!({"ok": true, "result": result}).to_string()
}

struct Program {
    child: Child,
    telegram: Shared,
}

impl Program {
    async fn start() -> Program {
        let telegram = Shared::default();
        let app = Router::new().fallback(answer).with_state(telegram.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        let settings = new_database().await;
        run_migrate(&settings);
        let mut command = Command::new(env!("CARGO_BIN_EXE_xeb"));
        command
            .arg("serve")
            .env_clear()
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        for (name, value) in program_env(&settings, &free_address()) {
            command.env(name, value);
        }
        command.env("TGAPIBase", base);
        Program {
            child: command.spawn().unwrap(),
            telegram,
        }
    }

    fn push(&self, text: &str, joining: Option<&str>) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let mut message = json!({"message_id": 1, "date": now, "chat": {"id": GROUP},
            "from": {"id": USER, "first_name": "Alice"}, "text": text});
        if let Some(name) = joining {
            message["new_chat_members"] = json!([{"id": 7, "first_name": name}]);
        }
        let mut t = self.telegram.lock().unwrap();
        t.next_id += 1;
        let update = json!({"update_id": t.next_id, "message": message});
        t.pending.push(update);
    }

    /// Waits until everything pushed has been taken and handled, then returns what was said.
    async fn settle(&self) -> Vec<String> {
        let started = Instant::now();
        while !self.telegram.lock().unwrap().pending.is_empty() {
            assert!(started.elapsed() < Duration::from_secs(20), "not taken");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        tokio::time::sleep(Duration::from_millis(700)).await;
        std::mem::take(&mut self.telegram.lock().unwrap().sent)
    }

    /// Stops the program, which must still be running, and returns its log.
    fn stop(mut self) -> String {
        assert!(self.child.try_wait().unwrap().is_none(), "it had ended");
        let killed = Command::new("sh")
            .args(["-c", &format!("kill -TERM {}", self.child.id())])
            .status()
            .unwrap();
        assert!(killed.success());
        let output = self.child.wait_with_output().unwrap();
        assert!(output.status.success(), "{}", output.status);
        String::from_utf8_lossy(&output.stderr).to_string()
    }
}

#[cfg(feature = "test-hooks")]
mod with_hooks {
    use super::*;
    use xeb::bot::test_hooks::{FAILING_MEMBER, FAILING_TEXT};

    /// The tag in the one short line the chat got, checked to be in the log.
    fn tag_of(sent: &[String]) -> String {
        assert_eq!(sent.len(), 1, "{sent:?}");
        let line = &sent[0];
        assert!(line.starts_with("I ran into an error"), "{line}");
        assert!(!line.contains('\n'), "{line}");
        for inside in ["forced", "panic", "xeb", ".rs"] {
            assert!(!line.contains(inside), "{line}");
        }
        let tag = line.rsplit(' ').next().unwrap().to_string();
        assert!(
            tag.len() == 8 && tag.chars().all(|c| c.is_ascii_hexdigit()),
            "{line}"
        );
        tag
    }

    fn assert_nothing_private(log: &str) {
        for private in [PRIVATE, "21520579", "test-bot-token", "Alice"] {
            assert!(!log.contains(private), "{private}: {log}");
        }
    }

    #[tokio::test]
    async fn an_error_and_a_panic_are_tagged_in_chat_and_log_and_the_bot_goes_on() {
        let program = Program::start().await;
        program.push(&format!("/xetesterror {PRIVATE}"), None);
        let error = tag_of(&program.settle().await);
        program.push(&format!("/xetestpanic {PRIVATE}"), None);
        let panic = tag_of(&program.settle().await);
        assert_ne!(error, panic);
        // Still working.
        program.push("/xetesterror", None);
        tag_of(&program.settle().await);
        let log = program.stop();
        assert!(
            log.contains(&format!("[error {error}] /xetesterror: forced test error")),
            "{log}"
        );
        assert!(
            log.contains(&format!("[error {panic}] panic at src/bot/test_hooks.rs:")),
            "{log}"
        );
        assert!(
            log.contains(&format!("[error {panic}] /xetestpanic: panicked")),
            "{log}"
        );
        assert!(!log.contains("forced test panic"), "{log}");
        assert_nothing_private(&log);
    }

    #[tokio::test]
    async fn a_failing_join_gets_one_line_and_a_failing_message_none() {
        let program = Program::start().await;
        program.push("", Some(FAILING_MEMBER));
        // The member is still challenged, after the one line about the failing filter.
        let sent = program.settle().await;
        assert_eq!(sent.len(), 2, "{sent:?}");
        assert!(sent[1].starts_with("Welcome xetest-fail-join"), "{sent:?}");
        let tag = tag_of(&sent[..1]);
        program.push(&format!("{FAILING_TEXT} {PRIVATE}"), None);
        assert!(program.settle().await.is_empty());
        let log = program.stop();
        assert!(
            log.contains(&format!(
                "[error {tag}] test join filter: forced join filter error"
            )),
            "{log}"
        );
        assert!(
            log.contains("test message filter: forced message filter error"),
            "{log}"
        );
        assert_nothing_private(&log);
    }
}

#[cfg(not(feature = "test-hooks"))]
#[tokio::test]
async fn an_ordinary_build_has_no_way_to_be_made_to_fail() {
    let program = Program::start().await;
    program.push(&format!("/xetesterror {PRIVATE}"), None);
    program.push("/xetestpanic", None);
    program.push("xetest-fail-message", None);
    program.push("", Some("xetest-fail-join"));
    // Only the join is answered, with the ordinary welcome.
    let sent = program.settle().await;
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(sent[0].starts_with("Welcome xetest-fail-join"), "{sent:?}");
    let log = program.stop();
    assert!(!log.contains("[error "), "{log}");
    assert!(!log.contains(PRIVATE), "{log}");
}
