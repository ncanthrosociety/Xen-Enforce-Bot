//! `/xeinvalidate`: read the group's settings from the database again.

use super::Invocation;
use crate::bot::{Command, Context, Task};

/// As the old bot says it; there is no translation.
const REPLY: &str = "DEVEL01: Cached configuration marked as invalidated :: Configuration will \
                     be re-queried from the database on next update.";

pub struct Invalidate;

impl Command for Invalidate {
    fn name(&self) -> &'static str {
        "/xeinvalidate"
    }

    fn run<'a>(&'a self, context: &'a Context<'a>, _: &'a Invocation<'a>) -> Task<'a, ()> {
        Box::pin(async move {
            context.services.groups.invalidate(context.group());
            context.say(REPLY).await;
            Ok(())
        })
    }
}
