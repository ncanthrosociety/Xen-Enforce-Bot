//! New members: challenged, then verified or removed.

pub mod challenge;
pub mod check;
pub mod expiry;
mod success;
pub mod text;

use crate::bot::Hooks;

/// Registers what this module does. **Call it after every join filter**: the challenge is for
/// those the filters let through.
pub fn add(hooks: &mut Hooks, endpoint: &str) {
    hooks.on_join(challenge::Challenge::new(endpoint.to_string()));
    hooks.job(check::Checker);
}
