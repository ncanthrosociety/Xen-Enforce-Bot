//! `mediadelay`: nothing before verifying, and no media for some hours after.

use super::record_of_sender;
use crate::bot::{Context, Flow, MessageHandler, Task};
use crate::clock::now;
use crate::verification::text::mention_name;

pub(super) struct MediaDelay;

impl MessageHandler for MediaDelay {
    fn name(&self) -> &'static str {
        "mediadelay"
    }

    fn message<'a>(&'a self, context: &'a Context<'a>) -> Task<'a, Flow> {
        Box::pin(async move {
            if !context.settings.mediadelay {
                return Ok(Flow::Continue);
            }
            let message = context.message;
            let Some(sender) = &message.from else {
                return Ok(Flow::Continue);
            };
            // An admin who vouched for a member lifted the delay too.
            let Some(record) = record_of_sender(context).await?.filter(|r| !r.trusted) else {
                return Ok(Flow::Continue);
            };
            let name = mention_name(sender);
            let reply = if record.verified {
                let hours = context.settings.mediadelaytime;
                let has_media = message.photo.is_some()
                    || message.video.is_some()
                    || message.video_note.is_some()
                    || message.document.is_some();
                let waiting = record
                    .verified_at
                    .is_some_and(|at| at + i64::from(hours) * 3600 >= now());
                if !(has_media && waiting) {
                    return Ok(Flow::Continue);
                }
                context.text("feature/mediaDelay", &[&name, &hours.to_string()])
            } else {
                context.text("feature/mediaDelayWarn", &[&name])
            };
            context.say_for_a_while(&reply).await;
            context.delete().await;
            Ok(Flow::Continue)
        })
    }
}
