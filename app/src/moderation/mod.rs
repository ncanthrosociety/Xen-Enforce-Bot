//! The filters a group can switch on, and the commands that switch them.

mod join;
mod message;

pub use message::{PhraseFileError, Phrases};

use crate::bot::commands::attack_mode::AttackModeSwitch;
use crate::bot::commands::filters::FilterSwitch;
use crate::bot::commands::invalidate::Invalidate;
use crate::bot::commands::set_language::SetLanguage;
use crate::bot::commands::set_media_time::SetMediaTime;
use crate::bot::{Context, Hooks, VerifiedHandler};
use crate::clock::now;
use crate::store::UserId;
use crate::telegram::Ban;

/// What this module does when a member verifies.
pub fn verified_handlers() -> Vec<Box<dyn VerifiedHandler>> {
    vec![Box::new(join::Unmute)]
}

/// Registers what this module does. **Call it before `verification::add`**: its join filters
/// come before the challenge.
pub fn add(hooks: &mut Hooks, phrases: Phrases) {
    join::add(hooks);
    message::add(hooks, phrases);
    hooks.command(FilterSwitch::ENABLE);
    hooks.command(FilterSwitch::DISABLE);
    hooks.command(AttackModeSwitch::ENABLE);
    hooks.command(AttackModeSwitch::DISABLE);
    hooks.command(SetMediaTime);
    hooks.command(SetLanguage);
    hooks.command(Invalidate);
}

/// Bans, and records why. False if Telegram did not accept the ban, so nothing may be claimed.
async fn ban_and_record(context: &Context<'_>, user: UserId, ban: Ban, cause: &str) -> bool {
    let group = context.group();
    let client = &context.services.client;
    // A refusal is logged by the client.
    if client.ban_member(group, user, ban).await.is_err() {
        return false;
    }
    let store = &context.services.store;
    if let Err(error) = store.record_removal(user, group, cause, now()).await {
        tracing::warn!(%group, %error, "a removal cannot be recorded");
    }
    true
}
