//! The core of the Telegram client: what is sent, what comes back, and that the token never
//! reaches an error or a log. Telegram is a fake on a local port.

use std::collections::VecDeque;
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{StatusCode, Uri};
use tokio::net::TcpListener;
use tracing_subscriber::fmt::MakeWriter;
use xeb::crypto::Secret;
use xeb::telegram::{Client, POLL_SECONDS, REQUEST_TIMEOUT, TelegramError};

const TOKEN: &str = "123456:test-bot-token-9f8e7d6c5b4a";

#[derive(Clone, Default)]
struct Fake {
    answers: Arc<Mutex<VecDeque<(u16, String)>>>,
    requests: Arc<Mutex<Vec<(String, String)>>>,
    delay: Duration,
}

async fn answer(State(fake): State<Fake>, uri: Uri, body: Bytes) -> (StatusCode, String) {
    fake.requests.lock().unwrap().push((
        uri.path().to_string(),
        String::from_utf8_lossy(&body).to_string(),
    ));
    tokio::time::sleep(fake.delay).await;
    let next = fake.answers.lock().unwrap().pop_front();
    let (status, text) = next.unwrap_or((200, r#"{"ok":true,"result":true}"#.to_string()));
    (StatusCode::from_u16(status).unwrap(), text)
}

async fn serve(fake: Fake) -> String {
    let app = Router::new().fallback(answer).with_state(fake);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    base
}

async fn with_answers(answers: &[(u16, &str)]) -> (Client, Fake) {
    let fake = Fake::default();
    fake.answers
        .lock()
        .unwrap()
        .extend(answers.iter().map(|(s, t)| (*s, t.to_string())));
    let base = serve(fake.clone()).await;
    (Client::new(Some(&base), Secret::new(TOKEN)).unwrap(), fake)
}

/// Everything logged while the returned guard lives, at every level.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(data);
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Log {
    type Writer = Log;
    fn make_writer(&'a self) -> Log {
        self.clone()
    }
}

impl Log {
    fn capture() -> (Log, tracing::subscriber::DefaultGuard) {
        let log = Log::default();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::INFO)
            .with_ansi(false)
            .with_writer(log.clone())
            .finish();
        let guard = tracing::subscriber::set_default(subscriber);
        (log, guard)
    }
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).to_string()
    }
}

fn assert_no_token(text: &str) {
    assert!(!text.contains(TOKEN), "{text}");
    assert!(!text.contains("test-bot-token"), "{text}");
}

#[tokio::test]
async fn a_call_is_form_encoded_to_the_method_and_returns_the_result() {
    let (client, fake) =
        with_answers(&[(200, r#"{"ok":true,"result":{"id":7},"extra":"ignored"}"#)]).await;
    let result = client
        .call(
            "sendMessage",
            &[("chat_id", "-100"), ("text", "a&b=c d\n+")],
        )
        .await
        .unwrap();
    assert_eq!(result["id"], 7);
    let requests = fake.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].0, format!("/bot{TOKEN}/sendMessage"));
    let sent: Vec<(String, String)> = form_urlencoded::parse(requests[0].1.as_bytes())
        .map(|(n, v)| (n.into_owned(), v.into_owned()))
        .collect();
    assert_eq!(
        sent,
        vec![
            ("chat_id".to_string(), "-100".to_string()),
            ("text".to_string(), "a&b=c d\n+".to_string())
        ]
    );
}

#[tokio::test]
async fn a_refusal_carries_telegrams_reason_and_is_logged() {
    let (log, _guard) = Log::capture();
    let (client, _) = with_answers(&[(
        400,
        r#"{"ok":false,"error_code":400,"description":"Bad Request: chat not found"}"#,
    )])
    .await;
    let error = client.call("sendMessage", &[]).await.unwrap_err();
    match &error {
        TelegramError::Refused {
            method,
            code,
            reason,
            retry_after,
        } => {
            assert_eq!(*method, "sendMessage");
            assert_eq!(*code, 400);
            assert_eq!(reason, "Bad Request: chat not found");
            assert_eq!(*retry_after, None);
        }
        other => panic!("{other:?}"),
    }
    let logged = log.text();
    assert!(
        logged.contains("sendMessage") && logged.contains("chat not found"),
        "{logged}"
    );
    assert_no_token(&logged);
    assert_no_token(&format!("{error} {error:?}"));
}

const SLOW_DOWN: &str = r#"{"ok":false,"error_code":429,"description":"Too Many Requests","parameters":{"retry_after":1}}"#;

#[tokio::test]
async fn a_short_slow_down_is_waited_for_and_retried_once() {
    let (client, fake) = with_answers(&[(429, SLOW_DOWN)]).await;
    let started = Instant::now();
    assert_eq!(client.call("sendMessage", &[]).await.unwrap(), true);
    assert!(started.elapsed() >= Duration::from_secs(1));
    assert_eq!(fake.requests.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn a_second_slow_down_is_returned_not_retried_again() {
    let (client, fake) = with_answers(&[(429, SLOW_DOWN), (429, SLOW_DOWN)]).await;
    let error = client.call("sendMessage", &[]).await.unwrap_err();
    assert!(
        matches!(
            error,
            TelegramError::Refused {
                retry_after: Some(1),
                ..
            }
        ),
        "{error:?}"
    );
    assert_eq!(fake.requests.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn a_long_slow_down_is_returned_at_once() {
    for seconds in [30, 3600] {
        let answer = format!(
            r#"{{"ok":false,"error_code":429,"description":"Too Many Requests","parameters":{{"retry_after":{seconds}}}}}"#
        );
        let (client, fake) = with_answers(&[(429, &answer)]).await;
        let started = Instant::now();
        let error = client.call("sendMessage", &[]).await.unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(
            matches!(error, TelegramError::Refused { retry_after: Some(s), .. } if s == seconds),
            "{error:?}"
        );
        assert_eq!(fake.requests.lock().unwrap().len(), 1);
    }
}

#[tokio::test]
async fn an_answer_that_cannot_be_read_is_its_own_error() {
    for (status, body) in [
        (200, "<html>gateway</html>"),
        (200, ""),
        (200, r#"{"ok":true}"#),
        (200, r#"{"result":1}"#),
        (502, "bad gateway"),
        (302, ""),
    ] {
        let (client, _) = with_answers(&[(status, body)]).await;
        let error = client.call("getMe", &[]).await.unwrap_err();
        assert!(
            matches!(error, TelegramError::Unreadable { .. }),
            "{status} {body:?}: {error:?}"
        );
    }
}

#[tokio::test]
async fn a_reason_that_repeats_the_token_is_scrubbed() {
    let (log, _guard) = Log::capture();
    let echo = format!(r#"{{"ok":false,"error_code":404,"description":"no route /bot{TOKEN}/x"}}"#);
    let (client, _) = with_answers(&[(404, &echo)]).await;
    let error = client.call("getMe", &[]).await.unwrap_err();
    assert_no_token(&format!("{error} {error:?}"));
    assert_no_token(&log.text());
}

#[tokio::test]
async fn network_failures_never_show_the_token() {
    let (log, _guard) = Log::capture();
    // Nothing listens, the name does not resolve, and the answer never comes.
    let closed = {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        format!("http://{}", l.local_addr().unwrap())
    };
    let silent = serve(Fake {
        delay: Duration::from_secs(60),
        ..Fake::default()
    })
    .await;
    for base in [closed.as_str(), "http://name.invalid", silent.as_str()] {
        let client =
            Client::with_timeout(Some(base), Secret::new(TOKEN), Duration::from_millis(500))
                .unwrap();
        let error = client.call("getUpdates", &[]).await.unwrap_err();
        assert!(
            matches!(error, TelegramError::Network { .. }),
            "{base}: {error:?}"
        );
        assert_no_token(&format!("{error} {error:?} {error:#?}"));
        let mut source = std::error::Error::source(&error);
        while let Some(inner) = source {
            assert_no_token(&format!("{inner} {inner:?}"));
            source = inner.source();
        }
    }
    let logged = log.text();
    assert!(logged.contains("getUpdates"), "{logged}");
    assert_no_token(&logged);
}

#[tokio::test]
async fn the_client_itself_prints_no_token() {
    let client = Client::new(None, Secret::new(TOKEN)).unwrap();
    assert_no_token(&format!("{client:?}"));
}

#[test]
fn a_request_may_take_longer_than_a_long_poll() {
    assert!(REQUEST_TIMEOUT > Duration::from_secs(POLL_SECONDS + 5));
}
