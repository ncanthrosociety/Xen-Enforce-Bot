//! `verifymute`: a new member may send nothing until they have verified.

use std::sync::atomic::Ordering;

use crate::bot::{Context, Flow, JoinHandler, Services, Task, Verified, VerifiedHandler};
use crate::store::{GroupSettings, Verification};
use crate::telegram::{Ban, Permissions, User};

/// The last filter: whoever is left is muted, then challenged.
pub(super) struct Mute;

impl JoinHandler for Mute {
    fn name(&self) -> &'static str {
        "verifymute"
    }

    fn joined<'a>(&'a self, context: &'a Context<'a>, member: &'a User) -> Task<'a, Flow> {
        Box::pin(async move {
            if !context.settings.verifymute {
                return Ok(Flow::Continue);
            }
            let muted = context
                .services
                .client
                .restrict_member(
                    context.group(),
                    member.id,
                    Permissions::NOTHING,
                    Ban::Permanent,
                )
                .await;
            // With no answer the mute may well be in place, so it is remembered and lifted.
            if muted.map_or_else(|error| error.is_temporary(), |()| true) {
                context.muted.store(true, Ordering::Relaxed);
            }
            Ok(Flow::Continue)
        })
    }
}

/// Lifts the bot's own mute, whether or not the group still has `verifymute` on.
pub(in crate::moderation) struct Unmute;

impl VerifiedHandler for Unmute {
    fn name(&self) -> &'static str {
        "unmute"
    }

    fn verified<'a>(
        &'a self,
        services: &'a Services,
        record: &'a Verification,
        _: &'a GroupSettings,
    ) -> Task<'a, Verified> {
        Box::pin(async move {
            if !record.muted {
                return Ok(Verified::Done);
            }
            let lifted = services
                .client
                .restrict_member(
                    record.group_id,
                    record.user,
                    Permissions::EVERYTHING,
                    Ban::Permanent,
                )
                .await;
            match lifted {
                Ok(()) => {
                    services.store.set_muted(record.id, false).await?;
                    Ok(Verified::Done)
                }
                Err(error) if error.is_temporary() => Ok(Verified::TryAgainLater),
                // Refused, and logged by the client: asking again would not help.
                Err(_) => Ok(Verified::Done),
            }
        })
    }
}
