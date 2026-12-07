//! The Bot API methods the bot uses.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde_json::Value;

use super::{ChatMember, Client, Message, TelegramError, Update, User};
use crate::store::{GroupId, UserId};

/// Telegram treats a ban or restriction ending under 30 seconds from now as permanent;
/// this leaves room for the request to travel.
const SHORTEST: Duration = Duration::from_secs(35);
/// Telegram treats one longer than 366 days as permanent.
const LONGEST: Duration = Duration::from_secs(365 * 24 * 60 * 60);
/// Only these kinds of update are asked for. Sent every time, so nothing depends on what
/// Telegram remembers from an earlier call.
const ALLOWED_UPDATES: &str = r#"["message","edited_message"]"#;

/// How long a removal or restriction lasts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ban {
    Permanent,
    /// Never shorter than 35 seconds or longer than 365 days, so it stays temporary.
    For(Duration),
}

impl Ban {
    /// The `until_date` to send, counted from `now`; none for a permanent one.
    pub fn until_date(self, now: u64) -> Option<u64> {
        match self {
            Ban::Permanent => None,
            Ban::For(length) => Some(now + length.clamp(SHORTEST, LONGEST).as_secs()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseMode {
    Html,
}

/// What a member may send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Permissions {
    pub messages: bool,
    /// Audios, documents, photos, videos, video notes and voice notes.
    pub media: bool,
    /// Polls, stickers, animations, games and inline bots.
    pub other: bool,
    pub link_previews: bool,
}

impl Permissions {
    pub const NOTHING: Self = Self {
        messages: false,
        media: false,
        other: false,
        link_previews: false,
    };
    pub const EVERYTHING: Self = Self {
        messages: true,
        media: true,
        other: true,
        link_previews: true,
    };

    fn to_json(self) -> String {
        serde_json::json!({
            "can_send_messages": self.messages,
            "can_send_audios": self.media,
            "can_send_documents": self.media,
            "can_send_photos": self.media,
            "can_send_videos": self.media,
            "can_send_video_notes": self.media,
            "can_send_voice_notes": self.media,
            "can_send_polls": self.other,
            "can_send_other_messages": self.other,
            "can_add_web_page_previews": self.link_previews,
        })
        .to_string()
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Reads one update. An update with a message the bot cannot read is kept, empty, so it is
/// still confirmed instead of being delivered again for ever.
fn read_update(mut value: Value) -> Option<Update> {
    let update_id = value.get("update_id").and_then(Value::as_i64)?;
    let mut message = |field: &str| {
        let found = value.get_mut(field)?.take();
        match serde_json::from_value::<Message>(found) {
            Ok(message) => Some(message),
            Err(_) => {
                // The parser's error could quote the message, so it is not logged.
                tracing::warn!(update_id, field, "a message could not be read");
                None
            }
        }
    };
    Some(Update {
        update_id,
        message: message("message"),
        edited_message: message("edited_message"),
    })
}

impl Client {
    /// Calls a method and reads its result as `T`.
    async fn read<T: DeserializeOwned>(
        &self,
        method: &'static str,
        params: &[(&str, &str)],
    ) -> Result<T, TelegramError> {
        let result = self.call(method, params).await?;
        serde_json::from_value(result).map_err(|_| {
            let error = TelegramError::Unreadable {
                method,
                status: 200,
            };
            tracing::warn!(%error, "a Telegram request failed");
            error
        })
    }

    pub async fn get_me(&self) -> Result<User, TelegramError> {
        self.read("getMe", &[]).await
    }

    /// Updates from `offset` on, waiting up to `timeout` seconds for one. Asking from an
    /// offset tells Telegram that everything before it is dealt with.
    pub async fn get_updates(
        &self,
        offset: i64,
        limit: u32,
        timeout: u64,
    ) -> Result<Vec<Update>, TelegramError> {
        let updates: Vec<Value> = self
            .read(
                "getUpdates",
                &[
                    ("offset", &offset.to_string()),
                    ("limit", &limit.to_string()),
                    ("timeout", &timeout.to_string()),
                    ("allowed_updates", ALLOWED_UPDATES),
                ],
            )
            .await?;
        Ok(updates.into_iter().filter_map(read_update).collect())
    }

    pub async fn send_message(
        &self,
        group: GroupId,
        text: &str,
        parse_mode: Option<ParseMode>,
    ) -> Result<Message, TelegramError> {
        let group = group.to_string();
        let mut params = vec![("chat_id", group.as_str()), ("text", text)];
        if parse_mode == Some(ParseMode::Html) {
            params.push(("parse_mode", "HTML"));
        }
        self.read("sendMessage", &params).await
    }

    pub async fn delete_message(
        &self,
        group: GroupId,
        message_id: i64,
    ) -> Result<(), TelegramError> {
        self.call(
            "deleteMessage",
            &[
                ("chat_id", &group.to_string()),
                ("message_id", &message_id.to_string()),
            ],
        )
        .await?;
        Ok(())
    }

    pub async fn get_chat_member(
        &self,
        group: GroupId,
        user: UserId,
    ) -> Result<ChatMember, TelegramError> {
        self.read(
            "getChatMember",
            &[
                ("chat_id", &group.to_string()),
                ("user_id", &user.0.to_string()),
            ],
        )
        .await
    }

    /// How many profile photos the member has.
    pub async fn profile_photo_count(&self, user: UserId) -> Result<u64, TelegramError> {
        #[derive(serde::Deserialize)]
        struct Photos {
            total_count: u64,
        }
        let photos: Photos = self
            .read("getUserProfilePhotos", &[("user_id", &user.0.to_string())])
            .await?;
        Ok(photos.total_count)
    }

    pub async fn restrict_member(
        &self,
        group: GroupId,
        user: UserId,
        permissions: Permissions,
        length: Ban,
    ) -> Result<(), TelegramError> {
        let (group, user) = (group.to_string(), user.0.to_string());
        let permissions = permissions.to_json();
        let until = length.until_date(now()).map(|at| at.to_string());
        let mut params = vec![
            ("chat_id", group.as_str()),
            ("user_id", user.as_str()),
            ("permissions", permissions.as_str()),
            // Each permission applies as given, instead of some implying others.
            ("use_independent_chat_permissions", "true"),
        ];
        if let Some(until) = &until {
            params.push(("until_date", until));
        }
        self.call("restrictChatMember", &params).await?;
        Ok(())
    }

    pub async fn ban_member(
        &self,
        group: GroupId,
        user: UserId,
        length: Ban,
    ) -> Result<(), TelegramError> {
        let (group, user) = (group.to_string(), user.0.to_string());
        let until = length.until_date(now()).map(|at| at.to_string());
        let mut params = vec![("chat_id", group.as_str()), ("user_id", user.as_str())];
        if let Some(until) = &until {
            params.push(("until_date", until));
        }
        self.call("banChatMember", &params).await?;
        Ok(())
    }
}
