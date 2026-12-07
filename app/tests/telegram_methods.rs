//! Each method: what it sends and what it makes of the answer.

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::Uri;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use xeb::crypto::Secret;
use xeb::store::{GroupId, UserId};
use xeb::telegram::{Ban, Client, ParseMode, Permissions, TelegramError};

const GROUP: GroupId = GroupId(-1009999);
const USER: UserId = UserId(21520579);

type Sent = Arc<Mutex<Vec<(String, Vec<(String, String)>)>>>;

#[derive(Clone)]
struct Fake {
    result: Value,
    sent: Sent,
}

async fn answer(State(fake): State<Fake>, uri: Uri, body: Bytes) -> String {
    let method = uri.path().rsplit('/').next().unwrap().to_string();
    let params = form_urlencoded::parse(&body)
        .map(|(n, v)| (n.into_owned(), v.into_owned()))
        .collect();
    fake.sent.lock().unwrap().push((method, params));
    json!({"ok": true, "result": fake.result}).to_string()
}

async fn telegram(result: Value) -> (Client, Sent) {
    let sent: Sent = Arc::default();
    let app = Router::new().fallback(answer).with_state(Fake {
        result,
        sent: sent.clone(),
    });
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    (Client::new(Some(&base), Secret::new("1:t")).unwrap(), sent)
}

/// The one request made: its method and parameters.
fn only(sent: &Sent) -> (String, Vec<(String, String)>) {
    let sent = sent.lock().unwrap();
    assert_eq!(sent.len(), 1, "{sent:?}");
    sent[0].clone()
}

fn pairs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(n, v)| (n.to_string(), v.to_string()))
        .collect()
}

fn value<'a>(params: &'a [(String, String)], name: &str) -> Option<&'a str> {
    params
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, v)| v.as_str())
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

#[test]
fn a_timed_ban_is_never_one_telegram_reads_as_permanent() {
    assert_eq!(Ban::Permanent.until_date(1000), None);
    for (seconds, expected) in [
        (0, 35),
        (1, 35),
        (30, 35),
        (35, 35),
        (36, 36),
        (120, 120),
        (366 * 86_400, 365 * 86_400),
        (u64::MAX, 365 * 86_400),
    ] {
        assert_eq!(
            Ban::For(Duration::from_secs(seconds)).until_date(1000),
            Some(1000 + expected),
            "{seconds}"
        );
    }
}

#[tokio::test]
async fn me() {
    let (client, sent) = telegram(
        json!({"id": 1, "is_bot": true, "first_name": "Test", "username": "TestBot", "new": 1}),
    )
    .await;
    let me = client.get_me().await.unwrap();
    assert_eq!(me.username.as_deref(), Some("TestBot"));
    assert!(me.is_bot);
    assert_eq!(only(&sent), ("getMe".to_string(), vec![]));
}

#[tokio::test]
async fn updates_are_asked_for_with_the_kinds_wanted_every_time() {
    let (client, sent) = telegram(json!([])).await;
    assert!(client.get_updates(42, 100, 25).await.unwrap().is_empty());
    assert_eq!(
        only(&sent),
        (
            "getUpdates".to_string(),
            pairs(&[
                ("offset", "42"),
                ("limit", "100"),
                ("timeout", "25"),
                ("allowed_updates", r#"["message","edited_message"]"#),
            ])
        )
    );
}

#[tokio::test]
async fn updates_are_read_leniently_and_a_bad_one_does_not_spoil_the_rest() {
    let (client, _) = telegram(json!([
        {"update_id": 1, "message": {
            "message_id": 5, "date": 10, "chat": {"id": -1009999, "type": "supergroup"},
            "from": {"id": 21520579, "is_bot": false, "first_name": "Alice"},
            "text": "hi", "something_new": {"a": 1}}},
        {"update_id": 2, "message": {"message_id": "not a number"}},
        {"update_id": 3, "edited_message": {
            "message_id": 6, "date": 10, "edit_date": 20, "chat": {"id": -1009999},
            "sender_chat": {"id": -1009999},
            "new_chat_members": [{"id": 7, "first_name": "Bob"}]}},
        {"update_id": 4, "channel_post": {}},
        {"no_id": true}
    ]))
    .await;
    let updates = client.get_updates(0, 100, 0).await.unwrap();
    assert_eq!(
        updates.iter().map(|u| u.update_id).collect::<Vec<_>>(),
        vec![1, 2, 3, 4]
    );
    let first = updates[0].message.as_ref().unwrap();
    assert_eq!(first.text.as_deref(), Some("hi"));
    assert_eq!(first.chat.id, GROUP);
    assert_eq!(first.from.as_ref().unwrap().id, USER);
    assert!(!first.is_from_anonymous_admin());
    assert!(updates[1].message.is_none() && updates[1].edited_message.is_none());
    let edited = updates[2].edited_message.as_ref().unwrap();
    assert_eq!(edited.edit_date, 20);
    assert!(edited.is_from_anonymous_admin());
    assert_eq!(edited.new_chat_members.as_ref().unwrap()[0].id, UserId(7));
    assert!(updates[3].message.is_none());
}

#[tokio::test]
async fn nothing_about_a_member_or_a_message_is_printed() {
    let (client, _) = telegram(json!([{"update_id": 1, "message": {
        "message_id": 5, "chat": {"id": -1009999},
        "from": {"id": 21520579, "first_name": "Alice", "username": "alice_private"},
        "text": "very private words"}}]))
    .await;
    let updates = client.get_updates(0, 1, 0).await.unwrap();
    let message = updates[0].message.as_ref().unwrap();
    let printed = format!(
        "{:?} {:#?} {:?} {:?}",
        updates[0], updates, message, message.from
    );
    for private in ["very private words", "21520579", "Alice", "alice_private"] {
        assert!(!printed.contains(private), "{printed}");
    }
}

#[tokio::test]
async fn messages_are_sent_plain_or_as_html() {
    let reply = json!({"message_id": 1001, "date": 1, "chat": {"id": -1009999}});
    for (mode, extra) in [(None, None), (Some(ParseMode::Html), Some("HTML"))] {
        let (client, sent) = telegram(reply.clone()).await;
        let message = client.send_message(GROUP, "a <b>& c", mode).await.unwrap();
        assert_eq!(message.message_id, 1001);
        let (method, params) = only(&sent);
        assert_eq!(method, "sendMessage");
        assert_eq!(value(&params, "chat_id"), Some("-1009999"));
        assert_eq!(value(&params, "text"), Some("a <b>& c"));
        assert_eq!(value(&params, "parse_mode"), extra);
    }
}

#[tokio::test]
async fn deleting_a_message() {
    let (client, sent) = telegram(json!(true)).await;
    client.delete_message(GROUP, 77).await.unwrap();
    assert_eq!(
        only(&sent),
        (
            "deleteMessage".to_string(),
            pairs(&[("chat_id", "-1009999"), ("message_id", "77")])
        )
    );
}

#[tokio::test]
async fn only_creators_and_administrators_are_admins() {
    for (status, admin) in [
        ("creator", true),
        ("administrator", true),
        ("admin", true),
        ("member", false),
        ("restricted", false),
        ("left", false),
        ("kicked", false),
        ("Administrator", false),
    ] {
        let (client, sent) = telegram(json!({"status": status, "user": {"id": 21520579}})).await;
        let member = client.get_chat_member(GROUP, USER).await.unwrap();
        assert_eq!(member.is_admin(), admin, "{status}");
        assert_eq!(
            only(&sent).1,
            pairs(&[("chat_id", "-1009999"), ("user_id", "21520579")])
        );
    }
}

#[tokio::test]
async fn profile_photos_are_counted_and_a_malformed_answer_is_an_error() {
    let (client, sent) = telegram(json!({"total_count": 3, "photos": []})).await;
    assert_eq!(client.profile_photo_count(USER).await.unwrap(), 3);
    assert_eq!(
        only(&sent),
        (
            "getUserProfilePhotos".to_string(),
            pairs(&[("user_id", "21520579")])
        )
    );
    let (client, _) = telegram(json!(true)).await;
    let error = client.profile_photo_count(USER).await.unwrap_err();
    assert!(
        matches!(error, TelegramError::Unreadable { .. }),
        "{error:?}"
    );
}

#[tokio::test]
async fn a_permanent_ban_has_no_end_and_a_timed_one_does() {
    let (client, sent) = telegram(json!(true)).await;
    client
        .ban_member(GROUP, USER, Ban::Permanent)
        .await
        .unwrap();
    assert_eq!(
        only(&sent),
        (
            "banChatMember".to_string(),
            pairs(&[("chat_id", "-1009999"), ("user_id", "21520579")])
        )
    );

    let (client, sent) = telegram(json!(true)).await;
    let before = now();
    client
        .ban_member(GROUP, USER, Ban::For(Duration::from_secs(120)))
        .await
        .unwrap();
    let until: u64 = value(&only(&sent).1, "until_date")
        .unwrap()
        .parse()
        .unwrap();
    assert!((before + 120..=now() + 120).contains(&until), "{until}");
}

#[tokio::test]
async fn restrictions_name_every_kind_of_content_independently() {
    for (permissions, allowed) in [
        (Permissions::NOTHING, false),
        (Permissions::EVERYTHING, true),
    ] {
        let (client, sent) = telegram(json!(true)).await;
        client
            .restrict_member(GROUP, USER, permissions, Ban::Permanent)
            .await
            .unwrap();
        let (method, params) = only(&sent);
        assert_eq!(method, "restrictChatMember");
        assert_eq!(value(&params, "until_date"), None);
        assert_eq!(
            value(&params, "use_independent_chat_permissions"),
            Some("true")
        );
        let sent: Value = serde_json::from_str(value(&params, "permissions").unwrap()).unwrap();
        let fields = sent.as_object().unwrap();
        for name in [
            "can_send_messages",
            "can_send_audios",
            "can_send_documents",
            "can_send_photos",
            "can_send_videos",
            "can_send_video_notes",
            "can_send_voice_notes",
            "can_send_polls",
            "can_send_other_messages",
            "can_add_web_page_previews",
        ] {
            assert_eq!(fields.get(name), Some(&json!(allowed)), "{name}");
        }
        assert_eq!(fields.len(), 10, "{sent}");
    }
}
