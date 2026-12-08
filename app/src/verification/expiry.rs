//! A member's time ran out: remove them, for two minutes unless the group's attempt limit is
//! reached.

use std::num::NonZeroU32;
use std::time::Duration;

use super::success::ANNOUNCEMENT_SECONDS;
use super::text::mention_name;
use crate::bot::{HandlerError, Services};
use crate::i18n::Translations;
use crate::store::Verification;
use crate::telegram::Ban;

/// How long a member who ran out of time has to wait before rejoining.
const REJOIN_DELAY: Duration = Duration::from_secs(120);

/// What happens to a member whose time ran out.
pub fn removal_for(failures_including_this: u32, limit: Option<NonZeroU32>) -> Ban {
    match limit {
        Some(limit) if failures_including_this >= limit.get() => Ban::Permanent,
        _ => Ban::For(REJOIN_DELAY),
    }
}

/// Removes the member. **While Telegram cannot be reached nothing changes**, and the next
/// check tries again; a refusal is an answer, so the record then goes.
pub(super) async fn finish(
    services: &Services,
    record: &Verification,
    now: i64,
) -> Result<(), HandlerError> {
    let group = record.group_id;
    // Read first: nobody is banned if the group's settings cannot be read.
    let settings = services.groups.get(group).await?;
    // The name is for the announcement; asking also shows whether Telegram can be reached.
    let name = match services.client.get_chat_member(group, record.user).await {
        Ok(member) => member.user.as_ref().map(mention_name),
        Err(error) if error.is_temporary() => return Ok(()),
        Err(_) => None,
    };
    let limit = settings
        .max_attempts
        .and_then(|limit| NonZeroU32::new(u32::try_from(limit).ok()?));
    let Some(expiry) = services
        .store
        .begin_expiry(record.id, now, limit.is_some())
        .await?
    else {
        // Verified, or challenged again, in the meantime.
        return Ok(());
    };
    let failures = expiry
        .failures
        .and_then(|failures| u32::try_from(failures).ok())
        .unwrap_or(0);
    let ban = removal_for(failures, limit);
    let removed = match services.client.ban_member(group, record.user, ban).await {
        Ok(()) => true,
        Err(error) if error.is_temporary() => {
            expiry.abandon().await?;
            return Ok(());
        }
        Err(error) => {
            tracing::warn!(%group, %error, "a member who did not verify could not be removed");
            false
        }
    };
    // A ban for good that happened starts the count afresh, for when an admin lifts it.
    expiry.finish(removed && ban == Ban::Permanent).await?;
    for message in [record.message_id, record.join_message_id]
        .into_iter()
        .flatten()
    {
        let _ = services.client.delete_message(group, message).await;
    }
    // Nothing is said about a removal that did not happen.
    let Some(name) = name.filter(|_| removed && settings.verifyannounce) else {
        return Ok(());
    };
    let key = if ban == Ban::Permanent {
        "verify/userKicked"
    } else {
        "verify/userKickedDoubt"
    };
    let text = Translations::built_in().text(&settings.language, key, &[&name]);
    if let Ok(sent) = services.client.send_message(group, text.trim(), None).await {
        services
            .store
            .schedule_cleanup(group, sent.message_id, now, ANNOUNCEMENT_SECONDS)
            .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_reaching_the_limit_is_for_good() {
        let temporary = Ban::For(REJOIN_DELAY);
        let limit = NonZeroU32::new(3);
        assert_eq!(removal_for(1, limit), temporary);
        assert_eq!(removal_for(2, limit), temporary);
        assert_eq!(removal_for(3, limit), Ban::Permanent);
        // The limit was lowered below the count.
        assert_eq!(removal_for(5, limit), Ban::Permanent);
        assert_eq!(removal_for(1, NonZeroU32::new(1)), Ban::Permanent);
        assert_eq!(removal_for(99, None), temporary);
    }
}
