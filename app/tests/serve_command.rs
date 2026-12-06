//! `xeb serve`, run as the real program.

mod common;

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use common::{get, new_database};

fn env_for(settings: &xeb::config::Settings, listen: &str) -> Vec<(&'static str, String)> {
    let db = &settings.database;
    vec![
        ("POSTGRES_HOST", db.host.clone()),
        ("POSTGRES_PORT", db.port.to_string()),
        ("POSTGRES_DB", db.name.clone()),
        ("XEB_DB_USER", db.user.clone()),
        ("XEB_DB_PASSWORD", db.password.expose().to_string()),
        (
            "XEB_ENCRYPTION_KEY",
            settings.encryption_key.expose().to_string(),
        ),
        ("XEB_HASH_KEY", settings.hash_key.expose().to_string()),
        ("XEN_HCAPTCHA_SITEKEY", "test-sitekey".to_string()),
        ("XEN_HCAPTCHA_SECRET", "test-secret".to_string()),
        ("XEB_LISTEN", listen.to_string()),
    ]
}

fn run_migrate(settings: &xeb::config::Settings) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_xeb"));
    command.arg("migrate").env_clear();
    for (name, value) in env_for(settings, "127.0.0.1:0") {
        command.env(name, value);
    }
    assert!(command.output().unwrap().status.success());
}

fn free_address() -> String {
    let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    socket.local_addr().unwrap().to_string()
}

#[tokio::test]
async fn serve_answers_healthz_and_stops_on_sigterm() {
    let settings = new_database().await;
    run_migrate(&settings);
    let listen = free_address();
    let mut command = Command::new(env!("CARGO_BIN_EXE_xeb"));
    command
        .arg("serve")
        .env_clear()
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (name, value) in env_for(&settings, &listen) {
        command.env(name, value);
    }
    let mut child = command.spawn().unwrap();
    let addr: std::net::SocketAddr = listen.parse().unwrap();

    let started = Instant::now();
    loop {
        if tokio::net::TcpStream::connect(addr).await.is_ok() {
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "the server never listened"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(get(addr, "/healthz").await, (200, "ok".to_string()));

    let killed = Command::new("sh")
        .args(["-c", &format!("kill -TERM {}", child.id())])
        .status()
        .unwrap();
    assert!(killed.success());
    let deadline = Instant::now() + Duration::from_secs(10);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < deadline, "did not stop on SIGTERM");
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    assert!(status.success(), "{status}");
}

#[tokio::test]
async fn serve_with_missing_web_settings_names_them_and_fails() {
    let settings = new_database().await;
    let mut command = Command::new(env!("CARGO_BIN_EXE_xeb"));
    command.arg("serve").env_clear();
    for (name, value) in env_for(&settings, "127.0.0.1:0") {
        if !name.starts_with("XEN_HCAPTCHA") {
            command.env(name, value);
        }
    }
    let output = command.output().unwrap();
    assert!(!output.status.success());
    let message = String::from_utf8_lossy(&output.stderr);
    assert!(
        message.contains("XEN_HCAPTCHA_SITEKEY") && message.contains("XEN_HCAPTCHA_SECRET"),
        "{message}"
    );
}

#[tokio::test]
async fn serve_refuses_to_start_when_the_keys_do_not_match() {
    let settings = new_database().await;
    run_migrate(&settings);
    let mut command = Command::new(env!("CARGO_BIN_EXE_xeb"));
    command.arg("serve").env_clear();
    for (name, value) in env_for(&settings, &free_address()) {
        let value = if name == "XEB_HASH_KEY" {
            "a-completely-different-key-0123456789ab".to_string()
        } else {
            value
        };
        command.env(name, value);
    }
    let output = command.output().unwrap();
    assert!(!output.status.success());
    let shown = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(shown.contains("do not match"), "{shown}");
    assert!(!shown.contains("a-completely-different"), "{shown}");
}
