//! Members without an @username are removed.

use std::time::Duration;

use super::{Removal, remove};
use crate::bot::{Context, Flow, JoinHandler, Task};
use crate::telegram::User;

pub(super) struct NoHandle;

impl JoinHandler for NoHandle {
    fn name(&self) -> &'static str {
        "kicknohandle"
    }

    fn joined<'a>(&'a self, context: &'a Context<'a>, member: &'a User) -> Task<'a, Flow> {
        Box::pin(async move {
            if !context.settings.kicknohandle || member.username.is_some() {
                return Ok(Flow::Continue);
            }
            let removal = Removal {
                cause: "KICKNOHANDLE",
                reply: "feature/kickNoHandle/userKicked",
                length: Duration::from_secs(120),
            };
            Ok(remove(context, member, removal).await)
        })
    }
}
