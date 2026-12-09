//! `phraseban`: posting a blocked phrase gets the sender banned for good. The phrases are kept
//! in a file on the server, never in the program, and are never logged.

use std::path::Path;
use std::sync::Arc;

use crate::bot::{Context, Flow, MessageHandler, Task};
use crate::moderation::ban_and_record;
use crate::telegram::Ban;

#[derive(Debug, thiserror::Error)]
#[error("the phrase file {path} cannot be read: {reason}")]
pub struct PhraseFileError {
    path: String,
    reason: std::io::Error,
}

/// The blocked phrases, in lower case.
#[derive(Clone, Default)]
pub struct Phrases(Arc<[String]>);

impl Phrases {
    /// Reads one phrase per line. With no file there are none. A file that is named and cannot
    /// be read is an error, so that a typing mistake cannot switch the protection off.
    pub fn load(path: Option<&str>) -> Result<Self, PhraseFileError> {
        let Some(path) = path else {
            tracing::info!("no phrase file is set, so phraseban does nothing");
            return Ok(Self::default());
        };
        let content =
            std::fs::read_to_string(Path::new(path)).map_err(|reason| PhraseFileError {
                path: path.to_string(),
                reason,
            })?;
        let phrases = Self::from_lines(&content);
        tracing::info!(count = phrases.0.len(), "blocked phrases read");
        Ok(phrases)
    }

    pub fn from_lines(content: &str) -> Self {
        let phrases: Vec<String> = content
            .trim_start_matches('\u{feff}')
            .lines()
            .map(|line| line.trim().to_lowercase())
            // An empty phrase would be found in every message.
            .filter(|phrase| !phrase.is_empty())
            .collect();
        Self(phrases.into())
    }

    /// Whether the text holds a phrase, in any letter case.
    pub fn found_in(&self, text: &str) -> bool {
        let text = text.to_lowercase();
        self.0.iter().any(|phrase| text.contains(phrase.as_str()))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

pub(super) struct PhraseBan(pub(super) Phrases);

impl MessageHandler for PhraseBan {
    fn name(&self) -> &'static str {
        "phraseban"
    }

    fn message<'a>(&'a self, context: &'a Context<'a>) -> Task<'a, Flow> {
        Box::pin(async move {
            // Everyone's messages, with or without a record.
            let (Some(text), Some(sender)) = (&context.message.text, &context.message.from) else {
                return Ok(Flow::Continue);
            };
            if !context.settings.phraseban || !self.0.found_in(text) {
                return Ok(Flow::Continue);
            }
            let removed =
                ban_and_record(context, sender.id, Ban::Permanent, "KICKSPAMPHRASE").await;
            if removed {
                // Stays in the chat, so that admins can report a mistake.
                let id = sender.id.0.to_string();
                context
                    .say(&context.text("feature/phraseBan/userBanned", &[&id]))
                    .await;
            }
            context.delete().await;
            Ok(if removed { Flow::Stop } else { Flow::Continue })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phrases_are_found_as_plain_text_in_any_letter_case() {
        let phrases = Phrases::from_lines("\u{feff}Blue (Zebra)+\r\n  ÉCLAIR gratuit  \n");
        assert_eq!(phrases.len(), 2);
        assert!(phrases.found_in("a BLUE (ZEBRA)+ here"));
        assert!(phrases.found_in("éclair GRATUIT"));
        assert!(!phrases.found_in("blue zebra"));
    }

    #[test]
    fn blank_lines_are_not_phrases() {
        let phrases = Phrases::from_lines("\n   \n\t\n\u{a0}\n");
        assert!(phrases.is_empty());
        assert!(!phrases.found_in("anything at all"));
    }

    #[test]
    fn a_named_file_must_be_readable_and_none_is_fine() {
        assert!(Phrases::load(None).unwrap().is_empty());
        let error = Phrases::load(Some("/no/such/file")).err().unwrap();
        assert!(error.to_string().contains("/no/such/file"));
    }
}
