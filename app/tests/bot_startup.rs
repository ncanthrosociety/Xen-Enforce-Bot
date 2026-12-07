//! Starting and stopping `xeb serve` with its bot. The real program, a fake Telegram.

mod common;

use std::net::SocketAddr;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::State;
use common::{BOT_TOKEN, free_address, get, new_database, program_env, run_migrate};
use tokio::net::TcpListener;
use xeb::config::BotSettings;

#[derive(Clone)]
struct Telegram {
    asked: Arc<AtomicUsize>,
    /// How many requests fail before one succeeds.
    failures: usize,
    rejects: bool,
}

async fn answer(State(telegram): State<Telegram>) -> String {
    let before = telegram.asked.fetch_add(1, Ordering::SeqCst);
    if telegram.rejects {
        return r#"{"ok":false,"error_code":401,"description":"Unauthorized"}"#.to_string();
    }
    if before < telegram.failures {
        return r#"{"ok":false,"error_code":502,"description":"Bad Gateway"}"#.to_string();
    }
    r#"{"ok":true,"result":{"id":1,"is_bot":true,"first_name":"Test","username":"TestBot"}}"#
        .to_string()
}

async fn telegram(failures: usize, rejects: bool) -> (String, Arc<AtomicUsize>) {
    let asked = Arc::new(AtomicUsize::new(0));
    let app = Router::new().fallback(answer).with_state(Telegram {
        asked: asked.clone(),
        failures,
        rejects,
    });
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    (base, asked)
}

struct Program {
    child: Child,
    addr: SocketAddr,
}

impl Program {
    async fn start(telegram_base: Option<&str>) -> Program {
        let settings = new_database().await;
        run_migrate(&settings);
        let listen = free_address();
        let mut command = Command::new(env!("CARGO_BIN_EXE_xeb"));
        command
            .arg("serve")
            .env_clear()
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        for (name, value) in program_env(&settings, &listen) {
            command.env(name, value);
        }
        if let Some(base) = telegram_base {
            command.env("TGAPIBase", base);
        }
        Program {
            child: command.spawn().unwrap(),
            addr: listen.parse().unwrap(),
        }
    }

    async fn listening(&self) {
        let started = Instant::now();
        while tokio::net::TcpStream::connect(self.addr).await.is_err() {
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "never listened"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// Waits for the program to end: whether it succeeded, and its log.
    async fn ended(mut self) -> (bool, String) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while self.child.try_wait().unwrap().is_none() {
            assert!(Instant::now() < deadline, "the program did not end");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let output = self.child.wait_with_output().unwrap();
        let log = String::from_utf8_lossy(&output.stderr).to_string();
        assert!(!log.contains("test-bot-token"), "{log}");
        (output.status.success(), log)
    }

    async fn terminate(self) -> (bool, String) {
        let killed = Command::new("sh")
            .args(["-c", &format!("kill -TERM {}", self.child.id())])
            .status()
            .unwrap();
        assert!(killed.success());
        self.ended().await
    }
}

async fn until(asked: &AtomicUsize, times: usize) {
    let started = Instant::now();
    while asked.load(Ordering::SeqCst) < times {
        assert!(started.elapsed() < Duration::from_secs(20), "never asked");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[test]
fn the_bot_settings_keep_their_names_and_hide_the_token() {
    let read = |values: &[(&str, &str)]| {
        let values: Vec<(String, String)> = values
            .iter()
            .map(|(n, v)| (n.to_string(), v.to_string()))
            .collect();
        BotSettings::from_lookup(move |name| {
            values
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, v)| v.clone())
        })
    };
    let settings = read(&[("TGAPIKey", BOT_TOKEN), ("APIEndpoint", "https://x/?a=%s")]).unwrap();
    assert_eq!(settings.token.expose(), BOT_TOKEN);
    assert_eq!(settings.api_base, None);
    assert!(!format!("{settings:?}").contains("test-bot-token"));

    let missing = read(&[("TGAPIKey", "")]).unwrap_err().to_string();
    assert!(
        missing.contains("TGAPIKey") && missing.contains("APIEndpoint"),
        "{missing}"
    );
    let missing = read(&[("TGAPIKey", BOT_TOKEN)]).unwrap_err().to_string();
    assert!(
        missing.contains("APIEndpoint") && !missing.contains("TGAPIKey"),
        "{missing}"
    );
}

#[tokio::test]
async fn a_rejected_token_stops_the_whole_program_with_a_clear_message() {
    let (base, asked) = telegram(0, true).await;
    let program = Program::start(Some(&base)).await;
    let (success, log) = program.ended().await;
    assert!(!success, "{log}");
    assert!(
        log.contains("Telegram rejected the bot token; check TGAPIKey"),
        "{log}"
    );
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn with_telegram_unreachable_the_pages_work_and_a_stop_is_obeyed() {
    let program = Program::start(None).await;
    program.listening().await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(get(program.addr, "/healthz").await.0, 200);
    let (status, body) = get(program.addr, "/verify/index.php?actid=x").await;
    assert_eq!(status, 200);
    assert!(body.contains("not valid"), "{body}");
    let (success, log) = program.terminate().await;
    assert!(success, "{log}");
    assert!(log.contains("getMe could not reach Telegram"), "{log}");
}

#[tokio::test]
async fn the_bot_keeps_asking_until_telegram_answers() {
    let (base, asked) = telegram(2, false).await;
    let started = Instant::now();
    let program = Program::start(Some(&base)).await;
    until(&asked, 3).await;
    // Pauses of one second, then two.
    assert!(started.elapsed() >= Duration::from_secs(3));
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (success, log) = program.terminate().await;
    assert!(success, "{log}");
    assert!(log.contains("connected to Telegram"), "{log}");
}
