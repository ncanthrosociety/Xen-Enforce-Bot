//! Receiving updates: long polling, one update at a time and in order.
//!
//! An update is **confirmed to Telegram before it is handled**, so one that brings the
//! program down is not delivered again. A join is the exception in one respect: it is not
//! confirmed while the database cannot be reached, so the member is still challenged once
//! it returns.

use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::BotError;
use super::errors::{self, guard};
use crate::settings::Groups;
use crate::shutdown::Shutdown;
use crate::store::{GroupId, GroupSettings};
use crate::telegram::{Client, Message, POLL_SECONDS, TelegramError, Update};

/// Anything but a join older than this is ignored, so a restart does not replay the past.
const MAX_AGE_SECONDS: i64 = 300;
const BATCH: u32 = 100;
const FIRST_PAUSE: Duration = Duration::from_secs(1);
const LONGEST_PAUSE: Duration = Duration::from_secs(30);
/// An empty answer sooner than this means the poll was not held open; wait before asking
/// again, so the bot never spins.
const SHORTEST_POLL: Duration = Duration::from_secs(1);

/// A message ready to be handled, with its group's settings.
#[derive(Debug)]
pub struct Incoming {
    pub update_id: i64,
    pub message: Message,
    pub settings: Arc<GroupSettings>,
}

/// What is done with a message.
pub trait Handler: Send + Sync + 'static {
    fn handle(&self, incoming: Incoming) -> impl Future<Output = ()> + Send;

    /// Work that goes on beside polling. It must end once a stop is requested.
    fn background(&self, _shutdown: &Shutdown) -> impl Future<Output = ()> + Send {
        std::future::ready(())
    }
}

/// Waits that grow each time, up to half a minute.
struct Pauses(Duration);

impl Pauses {
    fn new() -> Self {
        Self(FIRST_PAUSE)
    }

    /// Waits; false if a stop was requested instead.
    async fn wait(&mut self, shutdown: &Shutdown) -> bool {
        let pause = self.0;
        self.0 = (pause * 2).min(LONGEST_PAUSE);
        tokio::select! {
            () = tokio::time::sleep(pause) => true,
            () = shutdown.wait() => false,
        }
    }

    fn reset(&mut self) {
        self.0 = FIRST_PAUSE;
    }
}

/// What was learned about a join's group before confirming it.
enum Join {
    Ready(Arc<GroupSettings>),
    /// The database answers but this group's settings cannot be read: skip it.
    Unreadable,
    /// A stop was requested while waiting; the join stays unconfirmed.
    Stopped,
}

pub async fn poll<H: Handler>(
    client: &Client,
    groups: &Groups,
    handler: &H,
    shutdown: &Shutdown,
) -> Result<(), BotError> {
    let mut offset = 0;
    let mut pauses = Pauses::new();
    while !shutdown.is_requested() {
        let asked = Instant::now();
        let updates = tokio::select! {
            updates = client.get_updates(offset, BATCH, POLL_SECONDS) => updates,
            () = shutdown.wait() => break,
        };
        let updates = match updates {
            Ok(updates) => updates,
            Err(TelegramError::Refused { code: 401, .. }) => return Err(BotError::TokenRejected),
            // Already logged by the client.
            Err(_) => {
                if !pauses.wait(shutdown).await {
                    break;
                }
                continue;
            }
        };
        if updates.is_empty() && asked.elapsed() < SHORTEST_POLL {
            tokio::select! {
                () = tokio::time::sleep(SHORTEST_POLL) => {}
                () = shutdown.wait() => break,
            }
        }
        for update in updates {
            if shutdown.is_requested() {
                break;
            }
            let next = update.update_id + 1;
            if !take(client, groups, handler, shutdown, update).await {
                // Not confirmed: this and the later updates are asked for again.
                pauses.wait(shutdown).await;
                break;
            }
            offset = next;
            pauses.reset();
        }
    }
    Ok(())
}

/// Confirms and handles one update. False if it could not be confirmed.
async fn take<H: Handler>(
    client: &Client,
    groups: &Groups,
    handler: &H,
    shutdown: &Shutdown,
    update: Update,
) -> bool {
    let update_id = update.update_id;
    // An edited message is handled as a message; other kinds of update carry neither.
    let message = update
        .edited_message
        .or(update.message)
        .filter(|message| !is_stale(message, now()));

    let mut settings = None;
    if let Some(message) = &message
        && message.new_chat_members.is_some()
    {
        match settings_for_join(groups, message.chat.id, shutdown).await {
            Join::Ready(found) => settings = Some(found),
            Join::Unreadable => return confirm(client, update_id).await,
            Join::Stopped => return false,
        }
    }

    if !confirm(client, update_id).await {
        return false;
    }
    let Some(message) = message else {
        return true;
    };
    let settings = match settings {
        Some(settings) => settings,
        None => match groups.get(message.chat.id).await {
            Ok(settings) => settings,
            Err(error) => {
                skipped(message.chat.id, &error);
                return true;
            }
        },
    };
    let group = message.chat.id;
    let incoming = Incoming {
        update_id,
        message,
        settings,
    };
    // Handlers are guarded one by one; this catches anything between them.
    let handled = guard(|| {
        Box::pin(async {
            handler.handle(incoming).await;
            Ok(())
        })
    })
    .await;
    if let Err(failure) = handled {
        errors::report(group, "handling an update", failure);
    }
    true
}

/// Tells Telegram this update need not be sent again.
async fn confirm(client: &Client, update_id: i64) -> bool {
    client.get_updates(update_id + 1, 1, 0).await.is_ok()
}

/// A join's settings, waiting as long as the database cannot be reached. Cached settings
/// are not enough: whatever challenges the member must be able to save.
async fn settings_for_join(groups: &Groups, group: GroupId, shutdown: &Shutdown) -> Join {
    let mut pauses = Pauses::new();
    loop {
        let attempt = async {
            if !groups.database_reachable().await {
                return None;
            }
            match groups.get(group).await {
                Ok(settings) => Some(Join::Ready(settings)),
                // Lost just now, or something wrong with this group alone.
                Err(error) => groups.database_reachable().await.then(|| {
                    skipped(group, &error);
                    Join::Unreadable
                }),
            }
        };
        let outcome = tokio::select! {
            outcome = attempt => outcome,
            () = shutdown.wait() => return Join::Stopped,
        };
        if let Some(outcome) = outcome {
            return outcome;
        }
        tracing::warn!(%group, "the database cannot be reached; a join is waiting");
        if !pauses.wait(shutdown).await {
            return Join::Stopped;
        }
    }
}

fn skipped(group: GroupId, error: &crate::store::StoreError) {
    tracing::warn!(%group, %error, "the group's settings cannot be read; an update is skipped");
}

/// Joins are never stale: a late challenge starts a new timer, while a dropped one would
/// let the member in unverified.
fn is_stale(message: &Message, now: i64) -> bool {
    message.new_chat_members.is_none()
        && now - message.date.max(message.edit_date) > MAX_AGE_SECONDS
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}
