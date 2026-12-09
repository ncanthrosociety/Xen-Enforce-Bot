//! A member has verified: tidy up and say so.

use super::text::{escape_html, mention_name};
use crate::bot::errors::{self, guard};
use crate::bot::{HandlerError, Services, Verified, VerifiedHandler};
use crate::cleanup::LIFETIME_SECONDS;
use crate::i18n::Translations;
use crate::store::{GroupSettings, Verification};
use crate::telegram::ParseMode;

/// A group's own success message is used only if it is longer than this (UTF-16).
const MINIMUM_MESSAGE_LENGTH: usize = 2;

pub(super) async fn finish(
    services: &Services,
    verified: &[Box<dyn VerifiedHandler>],
    record: &Verification,
    now: i64,
) -> Result<(), HandlerError> {
    let group = record.group_id;
    let settings = services.groups.get(group).await?;
    // Before the claim, so what cannot be done yet is tried again.
    let mut later = false;
    for handler in verified {
        match guard(|| handler.verified(services, record, &settings)).await {
            Ok(Verified::Done) => {}
            Ok(Verified::TryAgainLater) => later = true,
            Err(failure) => {
                errors::report(group, handler.name(), failure);
            }
        }
    }
    if later {
        return Ok(());
    }
    // Claimed before anything is said or deleted, so nothing is ever announced twice.
    if !services.store.claim_success(record.id).await? {
        return Ok(());
    }
    // A deletion Telegram refuses is logged by the client; the rest still happens.
    if let Some(welcome) = record.message_id {
        let _ = services.client.delete_message(group, welcome).await;
    }
    if !settings.dontdeletejoinmessage
        && let Some(join) = record.join_message_id
    {
        let _ = services.client.delete_message(group, join).await;
    }
    if settings.verifyannounce {
        announce(services, record, &settings, now).await?;
    }
    Ok(())
}

async fn announce(
    services: &Services,
    record: &Verification,
    settings: &GroupSettings,
    now: i64,
) -> Result<(), HandlerError> {
    let group = record.group_id;
    // Without a name there is nothing worth saying; the client has logged why.
    let Ok(member) = services.client.get_chat_member(group, record.user).await else {
        return Ok(());
    };
    let Some(user) = member.user else {
        return Ok(());
    };
    let name = escape_html(&mention_name(&user));
    let own = &settings.verifymessage;
    let text = if own.encode_utf16().count() > MINIMUM_MESSAGE_LENGTH {
        own.replace("%NAME", &name)
    } else {
        Translations::built_in().text(&settings.language, "verify/userVerified", &[&name])
    };
    if let Ok(sent) = services
        .client
        .send_message(group, &text, Some(ParseMode::Html))
        .await
    {
        services
            .store
            .schedule_cleanup(group, sent.message_id, now, LIFETIME_SECONDS)
            .await?;
    }
    Ok(())
}
