//! The bot-wide ban list. Nothing consults it yet (it is a later feature); it is stored,
//! encrypted, ready for when something does.

use sqlx::FromRow;

use super::{Store, StoreError, UserId};

/// One banned member and why, decrypted.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct BlacklistEntry {
    #[sqlx(rename = "user_id")]
    pub user: UserId,
    pub reason: String,
    pub added_at: i64,
}

impl Store {
    /// Adds a member. There is one entry per member: adding someone already listed changes
    /// nothing and returns `false`, so the first reason is kept.
    pub async fn blacklist_add(
        &self,
        user: UserId,
        reason: &str,
        now: i64,
    ) -> Result<bool, StoreError> {
        // $1 encryption key, $2 hash key, $3 user id, $4 reason, $5 time.
        let done = sqlx::query(
            "INSERT INTO blacklist (user_hash, user_enc, reason_enc, added_at) \
             VALUES (hmac($3::text, $2::text, 'sha256'), \
                     pgp_sym_encrypt($3::text, $1::text, 'cipher-algo=aes256, s2k-mode=1'), \
                     pgp_sym_encrypt($4::text, $1::text, 'cipher-algo=aes256, s2k-mode=1'), $5) \
             ON CONFLICT (user_hash) DO NOTHING",
        )
        .bind(self.keys.encryption.expose())
        .bind(self.keys.hash.expose())
        .bind(user.0.to_string())
        .bind(reason)
        .bind(now)
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// The member's entry, if they are listed.
    pub async fn blacklist_entry(
        &self,
        user: UserId,
    ) -> Result<Option<BlacklistEntry>, StoreError> {
        // $1 encryption key, $2 hash key, $3 user id.
        Ok(sqlx::query_as(
            "SELECT pgp_sym_decrypt(user_enc, $1::text)::bigint AS user_id, \
                    pgp_sym_decrypt(reason_enc, $1::text) AS reason, added_at \
             FROM blacklist WHERE user_hash = hmac($3::text, $2::text, 'sha256')",
        )
        .bind(self.keys.encryption.expose())
        .bind(self.keys.hash.expose())
        .bind(user.0.to_string())
        .fetch_optional(&self.pool)
        .await?)
    }

    /// Removes a member from the list. Returns whether they were on it.
    pub async fn blacklist_remove(&self, user: UserId) -> Result<bool, StoreError> {
        // $1 hash key, $2 user id.
        let done = sqlx::query(
            "DELETE FROM blacklist WHERE user_hash = hmac($2::text, $1::text, 'sha256')",
        )
        .bind(self.keys.hash.expose())
        .bind(user.0.to_string())
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() == 1)
    }
}
