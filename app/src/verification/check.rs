//! The timed checks, run beside polling. Every record is handled on its own: one that cannot
//! be read, or fails, is logged and tried again next time without holding up the others.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use super::{expiry, success};
use crate::bot::errors::{self, guard};
use crate::bot::{HandlerError, Job, Services, VerifiedHandler};
use crate::clock::every;
use crate::shutdown::Shutdown;

const EVERY: Duration = Duration::from_secs(15);

/// Looks once at every record that needs attention, with `now` as the time. Stops between
/// records if a stop has been requested.
pub async fn check(
    services: &Services,
    verified: &[Box<dyn VerifiedHandler>],
    shutdown: &Shutdown,
    now: i64,
) {
    let waiting = match services.store.due_verifications(now).await {
        Ok(waiting) => waiting,
        Err(error) => {
            tracing::warn!(%error, "the verification records cannot be listed");
            return;
        }
    };
    for (id, group) in waiting {
        if shutdown.is_requested() {
            return;
        }
        let one = guard(|| {
            Box::pin(async move {
                let Some(record) = services.store.verification(id).await? else {
                    return Ok::<(), HandlerError>(());
                };
                if record.verified && !record.notified {
                    success::finish(services, verified, &record, now).await?;
                } else if record.is_expired(now) {
                    expiry::finish(services, &record, now).await?;
                }
                Ok(())
            })
        })
        .await;
        if let Err(failure) = one {
            errors::report(group, "a verification record", failure);
        }
    }
}

/// Runs [`check`] when the bot starts, for what happened while it was off, and then every
/// quarter of a minute.
pub struct Checker;

impl Job for Checker {
    fn run<'a>(
        &'a self,
        services: &'a Services,
        verified: &'a [Box<dyn VerifiedHandler>],
        shutdown: &'a Shutdown,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(every(EVERY, shutdown, move |now| {
            check(services, verified, shutdown, now)
        }))
    }
}
