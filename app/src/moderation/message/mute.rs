//! `verifymute`: what a member who has not verified writes is deleted.

use super::record_of_sender;
use crate::bot::{Context, Flow, MessageHandler, Task};

pub(super) struct DeleteUnverified;

impl MessageHandler for DeleteUnverified {
    fn name(&self) -> &'static str {
        "verifymute"
    }

    fn message<'a>(&'a self, context: &'a Context<'a>) -> Task<'a, Flow> {
        Box::pin(async move {
            if !context.settings.verifymute || context.message.text.is_none() {
                return Ok(Flow::Continue);
            }
            if record_of_sender(context)
                .await?
                .is_some_and(|record| !record.verified)
            {
                context.delete().await;
            }
            Ok(Flow::Continue)
        })
    }
}
