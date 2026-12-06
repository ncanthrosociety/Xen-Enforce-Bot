//! A record of every time the bot removed a member, and why.

use sqlx::FromRow;

use super::{GroupId, Store, StoreError, UserId};

/// One removal, with the member's ID decrypted.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct Removal {
    pub id: i64,
    #[sqlx(rename = "user_id")]
    pub user: UserId,
    pub group_id: GroupId,
    /// Why: a short fixed word such as `ATTACKMODEON` or `VERIFYEXPIRE`.
    pub cause: String,
    pub occurred_at: i64,
}

impl Store {
    /// Records that a member was removed.
    pub async fn record_removal(
        &self,
        user: UserId,
        group: GroupId,
        cause: &str,
        now: i64,
    ) -> Result<(), StoreError> {
        // $1 encryption key, $2 hash key, $3 user id, $4 group, $5 cause, $6 time.
        sqlx::query(
            "INSERT INTO removals (user_hash, user_enc, group_id, cause, occurred_at) \
             VALUES (hmac($3::text, $2::text, 'sha256'), \
                     pgp_sym_encrypt($3::text, $1::text, 'cipher-algo=aes256, s2k-mode=1'), \
                     $4, $5, $6)",
        )
        .bind(self.keys.encryption.expose())
        .bind(self.keys.hash.expose())
        .bind(user.0.to_string())
        .bind(group)
        .bind(cause)
        .bind(now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Every removal of a member in a group, oldest first.
    pub async fn removals_for(
        &self,
        user: UserId,
        group: GroupId,
    ) -> Result<Vec<Removal>, StoreError> {
        // $1 encryption key, $2 hash key, $3 user id, $4 group.
        Ok(sqlx::query_as(
            "SELECT id, pgp_sym_decrypt(user_enc, $1::text)::bigint AS user_id, group_id, cause, \
                    occurred_at \
             FROM removals \
             WHERE user_hash = hmac($3::text, $2::text, 'sha256') AND group_id = $4 \
             ORDER BY id",
        )
        .bind(self.keys.encryption.expose())
        .bind(self.keys.hash.expose())
        .bind(user.0.to_string())
        .bind(group)
        .fetch_all(&self.pool)
        .await?)
    }
}
