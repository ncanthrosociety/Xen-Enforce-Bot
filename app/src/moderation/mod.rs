//! The filters a group can switch on, and the commands that switch them.

mod join;

use crate::bot::commands::attack_mode::AttackModeSwitch;
use crate::bot::commands::filters::FilterSwitch;
use crate::bot::{Hooks, VerifiedHandler};

/// What this module does when a member verifies.
pub fn verified_handlers() -> Vec<Box<dyn VerifiedHandler>> {
    vec![Box::new(join::Unmute)]
}

/// Registers what this module does. **Call it before `verification::add`**: its join filters
/// come before the challenge.
pub fn add(hooks: &mut Hooks) {
    join::add(hooks);
    hooks.command(FilterSwitch::ENABLE);
    hooks.command(FilterSwitch::DISABLE);
    hooks.command(AttackModeSwitch::ENABLE);
    hooks.command(AttackModeSwitch::DISABLE);
}
