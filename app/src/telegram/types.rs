//! What the bot reads from Telegram. Unknown fields are ignored and optional ones may be
//! absent. Types holding a member's data print without it, so no log line can.

use std::fmt;

use serde::Deserialize;
use serde::de::IgnoredAny;

use crate::store::{GroupId, UserId};

#[derive(Clone, Deserialize)]
pub struct User {
    pub id: UserId,
    #[serde(default)]
    pub is_bot: bool,
    #[serde(default)]
    pub first_name: String,
    pub last_name: Option<String>,
    pub username: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Chat {
    pub id: GroupId,
}

/// One marked part of a text. Only what kind it is matters.
#[derive(Debug, Clone, Deserialize)]
pub struct Entity {
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Markup {
    #[serde(default)]
    pub inline_keyboard: Vec<Vec<Button>>,
}

/// Which of these a button has says whether it opens an address.
#[derive(Debug, Clone, Deserialize)]
pub struct Button {
    pub url: Option<IgnoredAny>,
    pub login_url: Option<IgnoredAny>,
    pub web_app: Option<IgnoredAny>,
}

#[derive(Clone, Deserialize)]
pub struct Message {
    pub message_id: i64,
    #[serde(default)]
    pub date: i64,
    /// Zero for a message never edited.
    #[serde(default)]
    pub edit_date: i64,
    pub chat: Chat,
    pub from: Option<User>,
    /// Set when the message is sent on behalf of a chat.
    pub sender_chat: Option<Chat>,
    pub text: Option<String>,
    /// What Telegram marked in the text, and in a media caption.
    #[serde(default)]
    pub entities: Vec<Entity>,
    #[serde(default)]
    pub caption_entities: Vec<Entity>,
    /// Buttons under the message.
    pub reply_markup: Option<Markup>,
    pub new_chat_members: Option<Vec<User>>,
    // Only whether a message carries these matters, not what they are.
    pub photo: Option<IgnoredAny>,
    pub video: Option<IgnoredAny>,
    pub video_note: Option<IgnoredAny>,
    pub document: Option<IgnoredAny>,
    pub animation: Option<IgnoredAny>,
    pub audio: Option<IgnoredAny>,
    pub voice: Option<IgnoredAny>,
    pub story: Option<IgnoredAny>,
    /// The message this one answers.
    pub reply_to_message: Option<Box<Message>>,
}

impl Message {
    /// An administrator posting as the group itself.
    pub fn is_from_anonymous_admin(&self) -> bool {
        self.sender_chat
            .is_some_and(|sender| sender.id == self.chat.id)
    }
}

#[derive(Clone)]
pub struct Update {
    pub update_id: i64,
    pub message: Option<Message>,
    pub edited_message: Option<Message>,
}

#[derive(Clone, Deserialize)]
pub struct ChatMember {
    pub status: String,
    pub user: Option<User>,
}

impl ChatMember {
    pub fn is_admin(&self) -> bool {
        matches!(self.status.as_str(), "creator" | "administrator" | "admin")
    }
}

macro_rules! prints_without_content {
    ($($type:ident),+) => {
        $(impl fmt::Debug for $type {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!(stringify!($type), " { .. }"))
            }
        })+
    };
}
prints_without_content!(User, Message, ChatMember);

impl fmt::Debug for Update {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Update {{ update_id: {}, .. }}", self.update_id)
    }
}
