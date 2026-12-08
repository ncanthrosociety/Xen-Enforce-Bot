//! The time, and doing things at intervals. What is done is given the time as an argument, so
//! tests choose it instead of waiting.

use std::future::Future;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::shutdown::Shutdown;

/// Whole seconds since 1970, as stored in the database.
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// Does `work` at once and then every `period`, until a stop is requested. Work under way
/// is not cut off.
pub async fn every<F: Future<Output = ()>>(
    period: Duration,
    shutdown: &Shutdown,
    mut work: impl FnMut(i64) -> F,
) {
    let mut ticks = tokio::time::interval(period);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = ticks.tick() => {}
            () = shutdown.wait() => return,
        }
        work(now()).await;
    }
}
