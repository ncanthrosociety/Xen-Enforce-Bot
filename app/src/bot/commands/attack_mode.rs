//! `/xeattackenable` and `/xeattackdisable`.

use super::{Invocation, confirm};
use crate::bot::{Command, Context, Task};
use crate::store::Flag;

pub struct AttackModeSwitch {
    name: &'static str,
    on: bool,
}

impl AttackModeSwitch {
    pub const ENABLE: Self = Self {
        name: "/xeattackenable",
        on: true,
    };
    pub const DISABLE: Self = Self {
        name: "/xeattackdisable",
        on: false,
    };
}

impl Command for AttackModeSwitch {
    fn name(&self) -> &'static str {
        self.name
    }

    fn run<'a>(&'a self, context: &'a Context<'a>, _: &'a Invocation<'a>) -> Task<'a, ()> {
        Box::pin(async move {
            let saved = context
                .services
                .groups
                .set_flag(context.group(), Flag::AttackMode, self.on)
                .await;
            let done = if self.on {
                "feature/attackOn"
            } else {
                "feature/attackOff"
            };
            confirm(context, saved, &context.text(done, &[])).await;
            Ok(())
        })
    }
}
