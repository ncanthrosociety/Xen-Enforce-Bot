//! `/xesetmaxattempts <number>`: how many times a member may run out of time before the ban is
//! for good. `0` removes the limit.

use super::{Invocation, confirm};
use crate::bot::{Command, Context, Task};

const HIGHEST: i32 = 100;

pub struct SetMaxAttempts;

impl Command for SetMaxAttempts {
    fn name(&self) -> &'static str {
        "/xesetmaxattempts"
    }

    fn run<'a>(&'a self, context: &'a Context<'a>, command: &'a Invocation<'a>) -> Task<'a, ()> {
        Box::pin(async move {
            let Some(word) = command.words.first() else {
                context
                    .say(&context.text("basic/commands/badArgs", &[]))
                    .await;
                return Ok(());
            };
            let number = word.parse::<i32>().ok();
            let Some(number) = number.filter(|number| (0..=HIGHEST).contains(number)) else {
                context
                    .say(&context.text("config/maxAttemptsInvalid", &[]))
                    .await;
                return Ok(());
            };
            let saved = context
                .services
                .groups
                .set_max_attempts(context.group(), (number > 0).then_some(number))
                .await;
            let key = match number {
                0 => "config/maxAttemptsOff",
                1 => "config/maxAttemptsOne",
                _ => "config/maxAttemptsSet",
            };
            let done = context.text(key, &[&number.to_string()]);
            confirm(context, saved, &done).await;
            Ok(())
        })
    }
}
