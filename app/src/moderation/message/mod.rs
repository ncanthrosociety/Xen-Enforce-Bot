//! The filters a person's messages go through.

mod content;
mod early_media;
mod media_delay;
mod mute;
mod phrase_ban;

pub use phrase_ban::{PhraseFileError, Phrases};

use crate::bot::{Context, Hooks};
use crate::store::{StoreError, Verification};

/// **The order the filters run in.** One that removes the sender ends it; one that only deletes
/// the message does not.
pub(super) fn add(hooks: &mut Hooks, phrases: Phrases) {
    hooks.on_any_message(phrase_ban::PhraseBan(phrases));
    hooks.on_any_message(mute::DeleteUnverified);
    hooks.on_any_message(early_media::EarlyMedia);
    hooks.on_any_message(media_delay::MediaDelay);
}

/// The sender's record, for the filters that go by it. None for a join message: the record it
/// has just made must not get that same message deleted.
async fn record_of_sender<'a>(
    context: &'a Context<'_>,
) -> Result<Option<&'a Verification>, StoreError> {
    if context.message.new_chat_members.is_some() {
        return Ok(None);
    }
    context.sender_record().await
}
