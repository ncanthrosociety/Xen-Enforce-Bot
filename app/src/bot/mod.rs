//! The bot: connecting to Telegram, and (from the next tasks) handling what it sends.

use std::time::Duration;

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
pub async fn run(client: Client, shutdown: Shutdown) -> Result<(), BotError> {
    if connect(&client, &shutdown).await?.is_none() {
        return Ok(());
    }
    tracing::info!("connected to Telegram");
    shutdown.wait().await;
    Ok(())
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
