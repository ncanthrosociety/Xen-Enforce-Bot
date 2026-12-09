//! `/xesetverifytime <minutes>`: how long new members have to verify.

use super::{Invocation, confirm};
use crate::bot::{Command, Context, Task};
use crate::store::NumberSetting;

pub struct SetVerifyTime;

impl Command for SetVerifyTime {
    fn name(&self) -> &'static str {
        "/xesetverifytime"
    }

    fn run<'a>(&'a self, context: &'a Context<'a>, command: &'a Invocation<'a>) -> Task<'a, ()> {
        Box::pin(async move {
            let Some(word) = command.words.first() else {
                context
                    .say(&context.text("basic/commands/badArgs", &[]))
                    .await;
                return Ok(());
            };
            let Some(minutes) = word.parse::<i32>().ok().filter(|minutes| *minutes >= 1) else {
                context
                    .say(&context.text("config/dontUnderstandNumber", &[word]))
                    .await;
                return Ok(());
            };
            let saved = context
                .services
                .groups
                .set_number(context.group(), NumberSetting::VerifyDelay, minutes)
                .await;
            let minutes = minutes.to_string();
            let done = context.text("config/kicktimeChanged", &[&minutes]);
            confirm(context, saved, &done).await;
            Ok(())
        })
    }
}
