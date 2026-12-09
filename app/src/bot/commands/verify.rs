//! `/xeverify`, sent as a reply: an admin vouches for the author of the message replied to, or
//! for the members it announces if it is a join message.

use super::Invocation;
use crate::bot::{Command, Context, Task};
use crate::clock::now;
use crate::telegram::User;
use crate::verification::text::mention_name;

pub struct Verify;

impl Command for Verify {
    fn name(&self) -> &'static str {
        "/xeverify"
    }

    fn run<'a>(&'a self, context: &'a Context<'a>, _: &'a Invocation<'a>) -> Task<'a, ()> {
        Box::pin(async move {
            let Some(target) = &context.message.reply_to_message else {
                context
                    .say(&context.text("verify/manualVerifyFail", &[]))
                    .await;
                return Ok(());
            };
            // Whoever added them, a join message is about those who joined.
            let members = match &target.new_chat_members {
                Some(joined) => joined.as_slice(),
                None => target.from.as_slice(),
            };
            for member in members {
                verify(context, member).await;
            }
            Ok(())
        })
    }
}

/// The checker does the rest, as it does after the verification page.
async fn verify(context: &Context<'_>, member: &User) {
    let group = context.group();
    let saved = context
        .services
        .store
        .verify_member(member.id, group, now())
        .await;
    let key = match saved {
        Ok(true) => "verify/manualVerifySuccess",
        Ok(false) => "verify/manualVerifyNone",
        Err(error) => {
            tracing::warn!(%group, %error, "cannot verify a member by hand");
            "config/somethingWrong"
        }
    };
    context
        .say(&context.text(key, &[&mention_name(member)]))
        .await;
}
