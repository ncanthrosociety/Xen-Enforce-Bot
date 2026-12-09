//! Attack mode: nobody new is let in.

use std::time::Duration;

use super::{Removal, remove};
use crate::bot::{Context, Flow, JoinHandler, Task};
use crate::telegram::User;

pub(super) struct AttackMode;

impl JoinHandler for AttackMode {
    fn name(&self) -> &'static str {
        "attackmode"
    }

    fn joined<'a>(&'a self, context: &'a Context<'a>, member: &'a User) -> Task<'a, Flow> {
        Box::pin(async move {
            if !context.settings.attackmode {
                return Ok(Flow::Continue);
            }
            let removal = Removal {
                cause: "ATTACKMODEON",
                reply: "feature/attackMode/userKicked",
                length: Duration::from_secs(360),
            };
            Ok(remove(context, member, removal).await)
        })
    }
}
