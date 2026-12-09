//! New members: challenged, then verified or removed.

pub mod challenge;
pub mod check;
pub mod expiry;
mod success;
pub mod text;

use crate::bot::Hooks;
use crate::bot::commands::set_max_attempts::SetMaxAttempts;
use crate::bot::commands::set_message::SetMessage;
use crate::bot::commands::set_verify_time::SetVerifyTime;
use crate::bot::commands::verify::Verify;

/// Registers what this module does. **Call it after every join filter**: the challenge is for
/// those the filters let through.
pub fn add(hooks: &mut Hooks, endpoint: &str) {
    hooks.on_join(challenge::Challenge::new(endpoint.to_string()));
    hooks.job(check::Checker);
    hooks.command(SetMessage::new(endpoint.to_string()));
    hooks.command(Verify);
    hooks.command(SetVerifyTime);
    hooks.command(SetMaxAttempts);
}
