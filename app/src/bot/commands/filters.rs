//! `/xenablefilter <name>` and `/xdisablefilter <name>`.

use super::{Invocation, confirm};
use crate::bot::{Command, Context, Task};
use crate::store::Flag;

/// What admins call each switch. In any letter case.
const NAMES: [(&str, Flag); 10] = [
    ("attackmode", Flag::AttackMode),
    ("phraseban", Flag::PhraseBan),
    ("kicknohandle", Flag::KickNoHandle),
    ("kicknoicons", Flag::KickNoIcons),
    ("kickblacklisted", Flag::KickBlacklisted),
    ("kickunverifiedmedia", Flag::KickUnverifiedMedia),
    ("verifyannounce", Flag::VerifyAnnounce),
    ("verifymute", Flag::VerifyMute),
    ("mediadelay", Flag::MediaDelay),
    ("dontdeletejoinmessage", Flag::DontDeleteJoinMessage),
];

pub struct FilterSwitch {
    name: &'static str,
    on: bool,
}

impl FilterSwitch {
    pub const ENABLE: Self = Self {
        name: "/xenablefilter",
        on: true,
    };
    // Spelled as admins know it, without the "e".
    pub const DISABLE: Self = Self {
        name: "/xdisablefilter",
        on: false,
    };
}

impl Command for FilterSwitch {
    fn name(&self) -> &'static str {
        self.name
    }

    fn run<'a>(&'a self, context: &'a Context<'a>, command: &'a Invocation<'a>) -> Task<'a, ()> {
        Box::pin(async move {
            let Some(word) = command.words.first() else {
                context
                    .say(&context.text("basic/commands/badArgs", &[]))
                    .await;
                return Ok(());
            };
            let wanted = word.to_lowercase();
            let Some((_, flag)) = NAMES.iter().find(|(name, _)| *name == wanted) else {
                context
                    .say(&context.text("config/featureNotExist", &[&wanted]))
                    .await;
                return Ok(());
            };
            let saved = context
                .services
                .groups
                .set_flag(context.group(), *flag, self.on)
                .await;
            let done = if self.on {
                "config/featureEnabled"
            } else {
                "config/featureDisabled"
            };
            confirm(context, saved, &context.text(done, &[&wanted])).await;
            Ok(())
        })
    }
}
