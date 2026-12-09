//! The bot: connecting to Telegram and receiving what it sends.

pub mod commands;
pub mod errors;
mod poll;
mod route;
#[cfg(feature = "test-hooks")]
pub mod test_hooks;

use std::time::Duration;

pub use poll::{Handler, Incoming};
pub use route::{
    Command, Context, Flow, HandlerError, Hooks, Job, JoinHandler, MessageHandler, Router,
    Services, Task, Verified, VerifiedHandler,
};

use crate::settings::Groups;
use crate::shutdown::Shutdown;
use crate::telegram::{Client, TelegramError, User};

const FIRST_PAUSE: Duration = Duration::from_secs(1);
const LONGEST_PAUSE: Duration = Duration::from_secs(30);

#[derive(Debug, thiserror::Error)]
pub enum BotError {
    /// Trying again cannot help, so the program stops.
    #[error("Telegram rejected the bot token; check TGAPIKey")]
    TokenRejected,
}

/// Runs until a stop is requested. Telegram being unreachable only delays it.
/// `handler` is made once Telegram has said who the bot is.
pub async fn run<H: Handler>(
    client: Client,
    groups: Groups,
    handler: impl FnOnce(User) -> H + Send,
    shutdown: Shutdown,
) -> Result<(), BotError> {
    let Some(me) = connect(&client, &shutdown).await? else {
        return Ok(());
    };
    tracing::info!("connected to Telegram");
    let handler = handler(me);
    let polling = async {
        let polled = poll::poll(&client, &groups, &handler, &shutdown).await;
        // If polling gave up, the work beside it has to stop too.
        shutdown.request();
        polled
    };
    let (polled, ()) = tokio::join!(polling, handler.background(&shutdown));
    polled
}

/// Who the bot is, asking until Telegram answers, with growing pauses. `None` if a stop
/// was requested first.
async fn connect(client: &Client, shutdown: &Shutdown) -> Result<Option<User>, BotError> {
    let mut pause = FIRST_PAUSE;
    loop {
        let answer = tokio::select! {
            answer = client.get_me() => answer,
            () = shutdown.wait() => return Ok(None),
        };
        match answer {
            Ok(me) => return Ok(Some(me)),
            // Telegram's answers to a wrong token and to a malformed one.
            Err(TelegramError::Refused {
                code: 401 | 404, ..
            }) => return Err(BotError::TokenRejected),
            // Already logged by the client.
            Err(_) => {}
        }
        tokio::select! {
            () = tokio::time::sleep(pause) => {}
            () = shutdown.wait() => return Ok(None),
        }
        pause = (pause * 2).min(LONGEST_PAUSE);
    }
}
