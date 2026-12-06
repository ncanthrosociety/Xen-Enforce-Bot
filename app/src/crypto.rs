//! Secrets and keys. They print as `[redacted]`, so a stray `{:?}` or log line cannot leak them.

use std::fmt;

/// The shortest key accepted. Keys are random, not passwords, so this is a floor, not a target.
pub const MIN_KEY_BYTES: usize = 32;

/// A secret value, such as a password. Reading it takes an explicit `expose()`.
#[derive(Clone)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

/// A random key of at least [`MIN_KEY_BYTES`] bytes.
#[derive(Clone)]
pub struct Key(Secret);

/// The key was too short. It says nothing about the key itself.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("must be at least {MIN_KEY_BYTES} bytes")]
pub struct KeyTooShort;

impl Key {
    pub fn new(value: impl Into<String>) -> Result<Self, KeyTooShort> {
        let value = value.into();
        if value.len() < MIN_KEY_BYTES {
            return Err(KeyTooShort);
        }
        Ok(Self(Secret(value)))
    }

    pub fn expose(&self) -> &str {
        self.0.expose()
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

/// The two secrets that protect user data: one encrypts, the other makes lookup hashes.
#[derive(Debug, Clone)]
pub struct Keys {
    pub encryption: Key,
    pub hash: Key,
}
