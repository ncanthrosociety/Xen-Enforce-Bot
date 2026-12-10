//! What can go wrong with a request. Nothing here holds the request's address, which
//! contains the bot token.

#[derive(Debug, thiserror::Error)]
pub enum TelegramError {
    /// Telegram answered and said no.
    #[error("Telegram refused {method}: {reason}")]
    Refused {
        method: &'static str,
        code: i64,
        reason: String,
        /// Seconds Telegram asks the bot to wait, when it is asking it to slow down.
        retry_after: Option<u64>,
    },
    /// The request did not get through, or no answer came in time.
    #[error("{method} could not reach Telegram: {reason}")]
    Network {
        method: &'static str,
        reason: String,
    },
    /// Something answered, but not with what the Bot API sends.
    #[error("{method} got an unreadable answer (HTTP {status})")]
    Unreadable { method: &'static str, status: u16 },
}

impl TelegramError {
    /// Telegram gave no decision: it could not be reached, had trouble of its own, or asked
    /// the bot to slow down. Worth trying again later; any other refusal is not.
    pub fn is_temporary(&self) -> bool {
        match self {
            Self::Network { .. } | Self::Unreadable { .. } => true,
            Self::Refused {
                code, retry_after, ..
            } => *code >= 500 || *code == 429 || retry_after.is_some(),
        }
    }
}
