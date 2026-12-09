//! `kickunverifiedmedia`: a photo or a link before verifying gets the sender removed.

use std::time::Duration;

use super::record_of_sender;
use crate::bot::{Context, Flow, MessageHandler, Task};
use crate::moderation::ban_and_record;
use crate::telegram::{Ban, Message};

/// Matched as written, in any letter case.
const LINK_SIGNS: [&str; 3] = ["http://", "https://", ".com"];
const LENGTH: Duration = Duration::from_secs(500);

pub(super) struct EarlyMedia;

fn is_early_media(message: &Message) -> bool {
    let has_link = message.text.as_ref().is_some_and(|text| {
        let text = text.to_lowercase();
        LINK_SIGNS.iter().any(|sign| text.contains(sign))
    });
    has_link || message.photo.is_some()
}

impl MessageHandler for EarlyMedia {
    fn name(&self) -> &'static str {
        "kickunverifiedmedia"
    }

    fn message<'a>(&'a self, context: &'a Context<'a>) -> Task<'a, Flow> {
        Box::pin(async move {
            if !context.settings.kickunverifiedmedia || !is_early_media(context.message) {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Message {
        serde_json::from_value(serde_json::json!({
            "message_id": 1, "chat": {"id": 1}, "text": text
        }))
        .unwrap()
    }

    #[test]
    fn only_a_literal_sign_of_a_link_counts() {
        for link in ["see HTTP://x", "https://x", "x.example.COM", "a.company"] {
            assert!(is_early_media(&text(link)), "{link}");
        }
        for plain in ["welcome", "a com b", "http:/x", "hello"] {
            assert!(!is_early_media(&text(plain)), "{plain}");
        }
    }
}
