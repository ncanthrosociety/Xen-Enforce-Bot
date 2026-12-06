//! The key check: proof of which keys a database was set up with.
//!
//! The keys reach PostgreSQL only as bound parameters, never as part of the SQL text.
//! Nothing here writes unless the database is known to hold no user data.

use super::{Store, StoreError};

/// A known sample. It is not secret; what matters is that it only decrypts under the right key.
const SAMPLE: &str = "xeb key check";

/// PostgreSQL's error code for "wrong key or corrupt data" from `pgp_sym_decrypt`.
const WRONG_KEY: &str = "39000";

/// Tables that hold user data. If any has a row, the database must already carry a key check.
const USER_DATA: [(&str, &str); 4] = [
    ("public.verify", "SELECT EXISTS (SELECT 1 FROM verify)"),
    (
        "public.verify_attempts",
        "SELECT EXISTS (SELECT 1 FROM verify_attempts)",
    ),
    ("public.removals", "SELECT EXISTS (SELECT 1 FROM removals)"),
    (
        "public.blacklist",
        "SELECT EXISTS (SELECT 1 FROM blacklist)",
    ),
];

/// What the stored check says about the keys in use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyCheck {
    /// The database has no key check yet.
    Missing,
    /// Both keys are the ones the database was set up with.
    Matches,
}

/// What [`Store::initialise_keys`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyInit {
    /// A new database: the check was written.
    Written,
    /// The check was already there and matches.
    AlreadyCorrect,
}

impl Store {
    /// Compares the keys in use with the stored check. Never writes.
    pub async fn check_keys(&self) -> Result<KeyCheck, StoreError> {
        let verdict = sqlx::query_scalar::<_, bool>(
            "SELECT pgp_sym_decrypt(encrypted, $1::text) = $3::text AND hashed = hmac($3::text, $2::text, 'sha256') \
             FROM key_check",
        )
        .bind(self.keys.encryption.expose())
        .bind(self.keys.hash.expose())
        .bind(SAMPLE)
        .fetch_optional(&self.pool)
        .await;
        match verdict {
            Ok(None) => Ok(KeyCheck::Missing),
            Ok(Some(true)) => Ok(KeyCheck::Matches),
            Ok(Some(false)) => Err(StoreError::KeyMismatch),
            Err(sqlx::Error::Database(e)) if e.code().as_deref() == Some(WRONG_KEY) => {
                Err(StoreError::KeyMismatch)
            }
            Err(other) => Err(other.into()),
        }
    }

    /// Startup check: the keys must match an existing check. A missing check is an error.
    pub async fn require_keys(&self) -> Result<(), StoreError> {
        match self.check_keys().await? {
            KeyCheck::Matches => Ok(()),
            KeyCheck::Missing => Err(StoreError::KeyCheckMissing),
        }
    }

    /// For `xeb migrate`: writes the check into a database that has none and holds no user
    /// data, or confirms an existing one. Refuses, writing nothing, in every other case.
    pub async fn initialise_keys(&self) -> Result<KeyInit, StoreError> {
        match self.check_keys().await? {
            KeyCheck::Matches => return Ok(KeyInit::AlreadyCorrect),
            KeyCheck::Missing => {}
        }
        if self.holds_user_data().await? {
            return Err(StoreError::UserDataWithoutKeyCheck);
        }
        sqlx::query(
            "INSERT INTO key_check (encrypted, hashed) \
             VALUES (pgp_sym_encrypt($3::text, $1::text, 'cipher-algo=aes256, s2k-mode=1'), hmac($3::text, $2::text, 'sha256')) \
             ON CONFLICT (only_row) DO NOTHING",
        )
        .bind(self.keys.encryption.expose())
        .bind(self.keys.hash.expose())
        .bind(SAMPLE)
        .execute(&self.pool)
        .await?;
        // Re-read, in case another process wrote a check at the same moment.
        match self.check_keys().await? {
            KeyCheck::Matches => Ok(KeyInit::Written),
            KeyCheck::Missing => Err(StoreError::KeyCheckMissing),
        }
    }

    async fn holds_user_data(&self) -> Result<bool, StoreError> {
        for (table, any_rows) in USER_DATA {
            let exists: bool = sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
                .bind(table)
                .fetch_one(&self.pool)
                .await?;
            if exists
                && sqlx::query_scalar::<_, bool>(any_rows)
                    .fetch_one(&self.pool)
                    .await?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
