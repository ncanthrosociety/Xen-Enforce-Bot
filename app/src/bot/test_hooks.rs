//! Ways to make the bot fail on purpose. **Only in test builds** (feature `test-hooks`):
//! the production image is built without it.

use super::commands::Invocation;
use super::{Command, Context, Flow, Hooks, JoinHandler, MessageHandler, Task};
use crate::telegram::User;

/// A member with this first name makes the join filter fail.
pub const FAILING_MEMBER: &str = "xetest-fail-join";
/// A message holding this makes the message filter fail.
pub const FAILING_TEXT: &str = "xetest-fail-message";

pub fn add(hooks: &mut Hooks) {
    hooks.command(ForcedError);
    hooks.command(ForcedPanic);
    hooks.on_join(FailingJoin);
    hooks.on_message(FailingMessage);
}

struct ForcedError;

impl Command for ForcedError {
    fn name(&self) -> &'static str {
        "/xetesterror"
    }
    fn run<'a>(&'a self, _: &'a Context<'a>, _: &'a Invocation<'a>) -> Task<'a, ()> {
        Box::pin(async { Err("forced test error".into()) })
    }
}

struct ForcedPanic;

impl Command for ForcedPanic {
    fn name(&self) -> &'static str {
        "/xetestpanic"
    }
    fn run<'a>(&'a self, context: &'a Context<'a>, command: &'a Invocation<'a>) -> Task<'a, ()> {
        Box::pin(async move {
            // The message holds what must never be logged, to prove it is not.
            let sender = context.message.from.as_ref().map(|from| from.id.0);
            panic!("forced test panic: {} {sender:?}", command.rest);
        })
    }
}

struct FailingJoin;

impl JoinHandler for FailingJoin {
    fn name(&self) -> &'static str {
        "test join filter"
    }
    fn joined<'a>(&'a self, _: &'a Context<'a>, member: &'a User) -> Task<'a, Flow> {
        Box::pin(async move {
            if member.first_name == FAILING_MEMBER {
                return Err("forced join filter error".into());
            }
            Ok(Flow::Continue)
        })
    }
}

struct FailingMessage;

impl MessageHandler for FailingMessage {
    fn name(&self) -> &'static str {
        "test message filter"
    }
    fn message<'a>(&'a self, context: &'a Context<'a>) -> Task<'a, Flow> {
        Box::pin(async move {
            let text = context.message.text.as_deref().unwrap_or_default();
            if text.contains(FAILING_TEXT) {
                return Err("forced message filter error".into());
            }
            Ok(Flow::Continue)
        })
    }
}
