//! `/xesetmediatime <hours>`: how long after verifying a member may not post media.

use super::{Invocation, confirm};
use crate::bot::{Command, Context, Task};
use crate::store::NumberSetting;

pub struct SetMediaTime;

impl Command for SetMediaTime {
    fn name(&self) -> &'static str {
        "/xesetmediatime"
    }

    fn run<'a>(&'a self, context: &'a Context<'a>, command: &'a Invocation<'a>) -> Task<'a, ()> {
        Box::pin(async move {
            let Some(word) = command.words.first() else {
                context
                    .say(&context.text("basic/commands/badArgs", &[]))
                    .await;
                return Ok(());
            };
            let Some(hours) = word.parse::<i32>().ok().filter(|hours| *hours >= 0) else {
                context
                    .say(&context.text("config/dontUnderstandNumber", &[word]))
                    .await;
                return Ok(());
            };
            let saved = context
                .services
                .groups
                .set_number(context.group(), NumberSetting::MediaDelayTime, hours)
                .await;
            let done = context.text("config/mediaTimeChanged", &[&hours.to_string()]);
            confirm(context, saved, &done).await;
            Ok(())
        })
    }
}
