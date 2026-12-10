//! The filters a joining member goes through, and what the removing ones have in common.

mod attack_mode;
mod mute;
mod no_handle;
mod no_photo;

use std::time::Duration;

pub(in crate::moderation) use mute::Unmute;

use crate::bot::{Context, Flow, Hooks};
use crate::cleanup;
use crate::moderation::ban_and_record;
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

/// Bans, then says so. If Telegram does not accept the ban nothing is claimed, and
/// the join goes on, so the member is not left unchecked.
async fn remove(context: &Context<'_>, member: &User, removal: Removal) -> Flow {
    let ban = Ban::For(removal.length);
    if !ban_and_record(context, member.id, ban, removal.cause).await {
        return Flow::Continue;
    }
    let reply = context.text(removal.reply, &[&member.first_name]);
    context.say_for_a_while(&reply).await;
    // The join message goes too, and later, like the reply.
    cleanup::later(
        context.services,
        context.group(),
        context.message.message_id,
    )
    .await;
    Flow::Stop
}
