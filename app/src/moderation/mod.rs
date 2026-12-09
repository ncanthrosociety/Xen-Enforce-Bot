//! The filters a group can switch on, and the commands that switch them.

use crate::bot::Hooks;
use crate::bot::commands::attack_mode::AttackModeSwitch;
use crate::bot::commands::filters::FilterSwitch;

/// Registers what this module does. **Call it before `verification::add`**: its join filters
/// come before the challenge.
pub fn add(hooks: &mut Hooks) {
    hooks.command(FilterSwitch::ENABLE);
    hooks.command(FilterSwitch::DISABLE);
    hooks.command(AttackModeSwitch::ENABLE);
    hooks.command(AttackModeSwitch::DISABLE);
}
