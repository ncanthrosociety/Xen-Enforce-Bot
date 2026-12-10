//! Members without a profile photo are removed.

use std::time::Duration;

use super::{Removal, remove};
use crate::bot::{Context, Flow, JoinHandler, Task};
use crate::telegram::User;

pub(super) struct NoPhoto;

impl JoinHandler for NoPhoto {
    fn name(&self) -> &'static str {
        "kicknoicons"
    }

    fn joined<'a>(&'a self, context: &'a Context<'a>, member: &'a User) -> Task<'a, Flow> {
        Box::pin(async move {
            if !context.settings.kicknoicons {
                return Ok(Flow::Continue);
            }
            // If Telegram cannot say, this fails and nobody is removed.
            if context
                .services
                .client
                .profile_photo_count(member.id)
                .await?
                > 0
            {
                return Ok(Flow::Continue);
            }
            let removal = Removal {
                cause: "KICKNOICONS",
                reply: "feature/kickNoIcons/userKicked",
                length: Duration::from_secs(120),
            };
            Ok(remove(context, member, removal).await)
        })
    }
}
