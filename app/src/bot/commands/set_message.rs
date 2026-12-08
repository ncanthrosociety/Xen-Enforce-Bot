//! `/xesetmessage <text>`: the group's own welcome message.

use super::Invocation;
use crate::bot::{Command, Context, Task};
use crate::store::TextSetting;
use crate::telegram::{ParseMode, TelegramError};
use crate::verification::challenge::welcome_problem;
use crate::verification::text::{escape_html, fill_welcome, mention_name};

/// Where the link ID goes in the preview's link; no member has this one.
const PREVIEW_LINK: &str = "preview";

pub struct SetMessage {
    /// The verification page's address, with `%s` where the link ID goes.
    endpoint: String,
}

impl SetMessage {
    pub fn new(endpoint: String) -> Self {
        Self { endpoint }
    }
}

impl Command for SetMessage {
    fn name(&self) -> &'static str {
        "/xesetmessage"
    }

    fn run<'a>(&'a self, context: &'a Context<'a>, command: &'a Invocation<'a>) -> Task<'a, ()> {
        Box::pin(async move {
            // Line breaks inside the text are kept as written.
            let text = command.rest.trim_end();
            if text.is_empty() {
                context
                    .say(&context.text("basic/commands/badArgs", &[]))
                    .await;
                return Ok(());
            }
            if let Some(problem) = welcome_problem(text) {
                context.say(&context.text(problem, &[])).await;
                return Ok(());
            }
            // Saved only if Telegram accepts it as it would be sent to a new member.
            if let Err(error) = self.preview(context, text).await {
                let TelegramError::Refused { reason, .. } = error else {
                    return Err(error.into());
                };
                context
                    .say(&context.text("config/messageRejected", &[&reason]))
                    .await;
                return Ok(());
            }
            let saved = context
                .services
                .groups
                .set_text(context.group(), TextSetting::VerifyAsk, text)
                .await;
            let reply = match saved {
                Ok(true) => "config/messageSet",
                Ok(false) => "config/somethingWrong",
                Err(error) => {
                    tracing::warn!(group = %context.group(), %error, "cannot save the welcome message");
                    "config/somethingWrong"
                }
            };
            context.say(&context.text(reply, &[])).await;
            Ok(())
        })
    }
}

impl SetMessage {
    /// Sends the text to the group, filled in with the admin as the new member.
    async fn preview(&self, context: &Context<'_>, text: &str) -> Result<(), TelegramError> {
        // An admin posting as the group has no name of their own.
        let name = match &context.message.from {
            Some(admin) if !admin.is_bot => escape_html(&mention_name(admin)),
            _ => "NewMember".to_string(),
        };
        let url = self.endpoint.replace("%s", PREVIEW_LINK);
        let minutes = context.settings.verifydelay.to_string();
        let preview = fill_welcome(text, &name, &url, &minutes);
        context
            .services
            .client
            .send_message(context.group(), &preview, Some(ParseMode::Html))
            .await?;
        Ok(())
    }
}
