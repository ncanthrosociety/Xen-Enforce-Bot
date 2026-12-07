//! Surviving errors and panics, and naming each with a short tag that can be quoted from
//! the chat and found in the log.

use std::cell::RefCell;
use std::collections::hash_map::RandomState;
use std::future::poll_fn;
use std::hash::BuildHasher;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::Poll;
use std::time::{SystemTime, UNIX_EPOCH};

use super::{HandlerError, Task};
use crate::store::GroupId;

/// Why something did not finish.
#[derive(Debug)]
pub enum Failure {
    Error(HandlerError),
    /// Already logged by the panic hook under this tag.
    Panic(String),
}

thread_local! {
    /// The tag the panic hook gave the latest panic on this thread.
    static PANIC_TAG: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Eight hexadecimal digits, different each time.
pub fn new_tag() -> String {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mixed = RandomState::new().hash_one((now, COUNT.fetch_add(1, Ordering::Relaxed)));
    format!("{:08x}", mixed & 0xffff_ffff)
}

/// Logs where a panic happened, and **not its message**, which can hold message text or
/// anything else the program had in hand.
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let tag = new_tag();
        match info.location() {
            Some(at) => tracing::error!("[error {tag}] panic at {}:{}", at.file(), at.line()),
            None => tracing::error!("[error {tag}] panic"),
        }
        PANIC_TAG.with(|last| *last.borrow_mut() = Some(tag));
    }));
}

/// Runs a task, turning a panic into a [`Failure`] instead of letting it travel up.
pub async fn guard<'a, T>(make: impl FnOnce() -> Task<'a, T>) -> Result<T, Failure> {
    let mut make = Some(make);
    let mut task: Option<Task<'a, T>> = None;
    poll_fn(move |context| {
        let polled = catch_unwind(AssertUnwindSafe(|| {
            if task.is_none() {
                task = make.take().map(|make| make());
            }
            task.as_mut().map(|task| task.as_mut().poll(context))
        }));
        match polled {
            Ok(Some(Poll::Ready(done))) => Poll::Ready(done.map_err(Failure::Error)),
            Ok(Some(Poll::Pending)) => Poll::Pending,
            // A panic. (`Ok(None)` would mean a task that panicked was polled again.)
            Ok(None) | Err(_) => Poll::Ready(Err(Failure::Panic(
                PANIC_TAG
                    .with(|last| last.borrow_mut().take())
                    .unwrap_or_else(new_tag),
            ))),
        }
    })
    .await
}

/// Logs a failure in full and returns its tag.
pub fn report(group: GroupId, what: &str, failure: Failure) -> String {
    match failure {
        Failure::Error(error) => {
            let tag = new_tag();
            tracing::error!(%group, "[error {tag}] {what}: {error}");
            tag
        }
        Failure::Panic(tag) => {
            tracing::error!(%group, "[error {tag}] {what}: panicked");
            tag
        }
    }
}
