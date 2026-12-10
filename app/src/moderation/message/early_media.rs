//! `kickunverifiedmedia`: media or a link before verifying gets the sender removed.

use std::time::Duration;

use super::content::{has_link, has_media};
use super::record_of_sender;
use crate::bot::{Context, Flow, MessageHandler, Task};
use crate::moderation::ban_and_record;
use crate::telegram::Ban;

const LENGTH: Duration = Duration::from_secs(500);

pub(super) struct EarlyMedia;

impl MessageHandler for EarlyMedia {
    fn name(&self) -> &'static str {
        "kickunverifiedmedia"
    }

    fn message<'a>(&'a self, context: &'a Context<'a>) -> Task<'a, Flow> {
        Box::pin(async move {
            if !context.settings.kickunverifiedmedia
                || !(has_link(context.message) || has_media(context.message))
            {
                return Ok(Flow::Continue);
            }
            let Some(sender) = &context.message.from else {
                return Ok(Flow::Continue);
            };
            if record_of_sender(context)
                .await?
                .is_none_or(|record| record.verified)
            {
                return Ok(Flow::Continue);
            }
            let removed =
                ban_and_record(context, sender.id, Ban::For(LENGTH), "KICKURLUNACTIVATED").await;
            if removed {
                let reply =
                    context.text("feature/kickEarlyMedia/userKicked", &[&sender.first_name]);
                context.say_for_a_while(&reply).await;
            }
            // The message goes whether or not the ban was accepted.
            context.delete().await;
            Ok(if removed { Flow::Stop } else { Flow::Continue })
        })
    }
}
