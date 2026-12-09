//! Challenging a new member: a welcome with their own link, and a record with a time limit.

use std::sync::atomic::Ordering;

use super::text::{escape_html, fill_welcome, mention_name};
use crate::bot::{Context, Flow, HandlerError, JoinHandler, Task};
use crate::clock::now;
use crate::store::NewVerification;
use crate::telegram::{Ban, Message, ParseMode, Permissions, User};

/// A group's own welcome is used only if it is longer than this, counted as Telegram and the
/// old bot count (UTF-16).
pub const MINIMUM_WELCOME_LENGTH: usize = 10;

/// Why `text` cannot be a group's own welcome, as the reply to give; `None` if it can.
pub fn welcome_problem(text: &str) -> Option<&'static str> {
    if !text.contains("%ACTURL") {
        Some("config/messageHelp")
    } else if !is_long_enough(text) {
        Some("config/messageTooShort")
    } else {
        None
    }
}

fn is_long_enough(text: &str) -> bool {
    text.encode_utf16().count() > MINIMUM_WELCOME_LENGTH
}

/// The last join handler: whoever no filter removed is challenged.
pub struct Challenge {
    /// The verification page's address, with `%s` where the link ID goes.
    endpoint: String,
}

impl Challenge {
    pub fn new(endpoint: String) -> Self {
        Self { endpoint }
    }
}

impl JoinHandler for Challenge {
    fn name(&self) -> &'static str {
        "challenge"
    }

    fn joined<'a>(&'a self, context: &'a Context<'a>, member: &'a User) -> Task<'a, Flow> {
        Box::pin(async move {
            let muted = context.muted.load(Ordering::Relaxed);
            let recorded = self.challenge(context, member, muted).await;
            // Without a record nothing would ever lift the mute.
            if muted && !matches!(recorded, Ok(true)) {
                // A refusal is logged by the client.
                let _ = context
                    .services
                    .client
                    .restrict_member(
                        context.group(),
                        member.id,
                        Permissions::EVERYTHING,
                        Ban::Permanent,
                    )
                    .await;
            }
            recorded?;
            Ok(Flow::Continue)
        })
    }
}

impl Challenge {
    /// Sends the welcome and records the member; false if no welcome could be delivered.
    async fn challenge(
        &self,
        context: &Context<'_>,
        member: &User,
        muted: bool,
    ) -> Result<bool, HandlerError> {
        // Asked of the database before anything is sent, so a link that could not be
        // saved is not handed out when the database is already gone.
        let link = context.services.store.new_link_id().await?;
        let url = self.endpoint.replace("%s", &link);
        let Some(welcome) = send_welcome(context, member, &url).await else {
            // Without a link the member cannot verify, so they must not be put on a timer.
            tracing::warn!(group = %context.group(), "No challenge could be delivered");
            return Ok(false);
        };
        let now = now();
        context
            .services
            .store
            .create_verification(&NewVerification {
                user: member.id,
                group: context.group(),
                challenge: &link,
                created_at: now,
                expires_at: now + i64::from(context.settings.verifydelay) * 60,
                muted,
                message_id: Some(welcome.message_id),
                join_message_id: Some(context.message.message_id),
            })
            .await?;
        Ok(true)
    }
}

/// The group's own welcome if it has one, and the built-in one if that cannot be sent.
async fn send_welcome(context: &Context<'_>, member: &User, url: &str) -> Option<Message> {
    let name = mention_name(member);
    let minutes = context.settings.verifydelay.to_string();
    let custom = &context.settings.verifyask;
    if is_long_enough(custom)
        && let Some(sent) = send_formatted(context, &name, |name| {
            fill_welcome(custom, name, url, &minutes)
        })
        .await
    {
        return Some(sent);
    }
    send_formatted(context, &name, |name| {
        context.text("captcha/userWelcome", &[name, &minutes, url])
    })
    .await
}

/// As HTML first, then the same without formatting. The text is built from the name each
/// time, because only the HTML version needs it escaped. A refusal is logged by the client.
async fn send_formatted(
    context: &Context<'_>,
    name: &str,
    text: impl Fn(&str) -> String,
) -> Option<Message> {
    let client = &context.services.client;
    let formatted = text(&escape_html(name));
    if let Ok(sent) = client
        .send_message(context.group(), &formatted, Some(ParseMode::Html))
        .await
    {
        return Some(sent);
    }
    client
        .send_message(context.group(), &text(name), None)
        .await
        .ok()
}
