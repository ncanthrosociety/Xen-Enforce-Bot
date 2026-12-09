//! The filters a joining member goes through, and what the removing ones have in common.

mod attack_mode;
mod mute;
mod no_handle;
mod no_photo;

use std::time::Duration;

pub(in crate::moderation) use mute::Unmute;

use crate::bot::{Context, Flow, Hooks};
use crate::cleanup::LIFETIME_SECONDS;
use crate::clock::now;
use crate::telegram::{Ban, User};

/// **The order the filters run in.** One that removes a member ends the join for them.
pub(super) fn add(hooks: &mut Hooks) {
    hooks.on_join(attack_mode::AttackMode);
    hooks.on_join(no_handle::NoHandle);
    hooks.on_join(no_photo::NoPhoto);
    hooks.on_join(mute::Mute);
    hooks.on_verified(Unmute);
}

/// Why and for how long a member is removed.
struct Removal {
    cause: &'static str,
    /// The reply's text, given the member's first name.
    reply: &'static str,
    length: Duration,
}

/// Bans, then records and says so. If Telegram does not accept the ban nothing is claimed, and
/// the join goes on, so the member is not left unchecked.
async fn remove(context: &Context<'_>, member: &User, removal: Removal) -> Flow {
    let services = context.services;
    let group = context.group();
    let ban = Ban::For(removal.length);
    // A refusal is logged by the client.
    if services
        .client
        .ban_member(group, member.id, ban)
        .await
        .is_err()
    {
        return Flow::Continue;
    }
    let now = now();
    if let Err(error) = services
        .store
        .record_removal(member.id, group, removal.cause, now)
        .await
    {
        tracing::warn!(%group, %error, "a removal cannot be recorded");
    }
    let text = context.text(removal.reply, &[&member.first_name]);
    let reply = services.client.send_message(group, &text, None).await;
    // The join message goes too, and later, like the reply.
    let temporary = [
        Some(context.message.message_id),
        reply.ok().map(|sent| sent.message_id),
    ];
    for message in temporary.into_iter().flatten() {
        if let Err(error) = services
            .store
            .schedule_cleanup(group, message, now, LIFETIME_SECONDS)
            .await
        {
            tracing::warn!(%group, %error, "a message cannot be queued for deletion");
        }
    }
    Flow::Stop
}
