//! `/xesetlang <code>`: the language the bot speaks in the group.

use super::{Invocation, confirm};
use crate::bot::{Command, Context, Task};
use crate::i18n::Translations;
use crate::store::TextSetting;

pub struct SetLanguage;

impl Command for SetLanguage {
    fn name(&self) -> &'static str {
        "/xesetlang"
    }

    fn run<'a>(&'a self, context: &'a Context<'a>, command: &'a Invocation<'a>) -> Task<'a, ()> {
        Box::pin(async move {
            let Some(word) = command.words.first() else {
                context
                    .say(&context.text("basic/commands/badArgs", &[]))
                    .await;
                return Ok(());
            };
            let code = word.to_lowercase();
            let translations = Translations::built_in();
            if !translations.supports(&code) {
                context
                    .say(&context.text("config/languageNotSupported", &[&code]))
                    .await;
                return Ok(());
            }
            let saved = context
                .services
                .groups
                .set_text(context.group(), TextSetting::Language, &code)
                .await;
            // Confirmed in the language just chosen.
            let done = translations.text(&code, "locale/languageChanged", &[&code]);
            confirm(context, saved, &done).await;
            Ok(())
        })
    }
}
