//! Deleting the bot's temporary messages once their time is up.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use crate::bot::{Job, Services, VerifiedHandler};
use crate::clock::{every, now};
use crate::shutdown::Shutdown;
use crate::store::GroupId;

/// How long the bot's temporary messages stay in the chat.
pub const LIFETIME_SECONDS: i32 = 30;
const PERIOD: Duration = Duration::from_secs(30);

/// Queues a message to be deleted once its time is up.
pub async fn later(services: &Services, group: GroupId, message_id: i64) {
    let queued = services
        .store
        .schedule_cleanup(group, message_id, now(), LIFETIME_SECONDS)
        .await;
    if let Err(error) = queued {
        tracing::warn!(%group, %error, "a message cannot be queued for deletion");
    }
}

/// Deletes every message that is due at `now`, and forgets it **whether or not Telegram
/// accepts the deletion**: a message that cannot be deleted never will be.
pub async fn sweep(services: &Services, shutdown: &Shutdown, now: i64) {
    let due = match services.store.due_cleanups(now).await {
        Ok(due) => due,
        Err(error) => {
            tracing::warn!(%error, "the messages to delete cannot be listed");
            return;
        }
    };
    for entry in due {
        if shutdown.is_requested() {
            return;
        }
        // A refusal is logged by the client.
        let _ = services
            .client
            .delete_message(entry.group_id, entry.message_id)
            .await;
        if let Err(error) = services.store.delete_cleanup(entry.id).await {
            tracing::warn!(group = %entry.group_id, %error, "a deleted message cannot be forgotten");
        }
    }
}

/// Runs [`sweep`] when the bot starts and then every half minute.
pub struct Sweeper;

impl Job for Sweeper {
    fn run<'a>(
        &'a self,
        services: &'a Services,
        _: &'a [Box<dyn VerifiedHandler>],
        shutdown: &'a Shutdown,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(every(PERIOD, shutdown, move |now| {
            sweep(services, shutdown, now)
        }))
    }
}
