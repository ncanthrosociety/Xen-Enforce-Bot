//! Verification records: one per member per group while they are being challenged.
//!
//! The member's ID is stored encrypted, with a keyed hash for lookups. The link ID the member
//! is given is stored only as a keyed hash, so it cannot be read back from the database.
//! Every statement is fixed text. Keys and values are bound parameters; each statement
//! says which parameter is which.

use sqlx::FromRow;

use super::{GroupId, Store, StoreError, UserId};

/// A verification record, with the member's ID decrypted.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct Verification {
    pub id: i64,
    #[sqlx(rename = "user_id")]
    pub user: UserId,
    pub group_id: GroupId,
    pub created_at: i64,
    pub expires_at: i64,
    pub verified_at: Option<i64>,
    pub verified: bool,
    pub notified: bool,
    pub trusted: bool,
    pub muted: bool,
    pub message_id: Option<i64>,
    pub join_message_id: Option<i64>,
}

impl Verification {
    /// Still unverified and past its time.
    pub fn is_expired(&self, now: i64) -> bool {
        !self.verified && self.expires_at < now
    }
}

/// What is needed to start challenging a member.
#[derive(Debug, Clone)]
pub struct NewVerification<'a> {
    pub user: UserId,
    pub group: GroupId,
    /// The link ID given to the member. Only its hash is stored.
    pub challenge: &'a str,
    pub created_at: i64,
    pub expires_at: i64,
    pub muted: bool,
    pub message_id: Option<i64>,
    pub join_message_id: Option<i64>,
}

/// Text with a NUL byte can never be a stored link ID, and PostgreSQL refuses it outright,
/// so a visitor could otherwise turn a lookup into an error. It is simply not found.
fn could_exist(link: &str) -> bool {
    !link.contains('\0')
}

// Parameter $1 is always the encryption key where a statement decrypts.
macro_rules! columns {
    () => {
        "id, pgp_sym_decrypt(user_enc, $1::text)::bigint AS user_id, group_id, created_at, \
         expires_at, verified_at, verified, notified, trusted, muted, message_id, join_message_id"
    };
}

impl Store {
    /// A new link ID: 16 random bytes from the database's secure generator, as hexadecimal,
    /// so unguessable and safe in an address as it is.
    pub async fn new_link_id(&self) -> Result<String, StoreError> {
        Ok(
            sqlx::query_scalar("SELECT encode(gen_random_bytes(16), 'hex')")
                .fetch_one(&self.pool)
                .await?,
        )
    }

    /// Starts a challenge. An earlier record for the same member in the same group is replaced.
    /// Returns the new record's id.
    pub async fn create_verification(&self, new: &NewVerification<'_>) -> Result<i64, StoreError> {
        let mut transaction = self.pool.begin().await?;
        // Delete: $1 user id, $2 hash key, $3 group.
        let replaced: Vec<bool> = sqlx::query_scalar(
            "DELETE FROM verify WHERE user_hash = hmac($1::text, $2::text, 'sha256') AND group_id = $3 \
             RETURNING muted",
        )
        .bind(new.user.0.to_string())
        .bind(self.keys.hash.expose())
        .bind(new.group)
        .fetch_all(&mut *transaction)
        .await?;
        // Telegram keeps a restriction when a member leaves and comes back, so a mute not yet
        // lifted is carried to the new record.
        let muted = new.muted || replaced.contains(&true);
        // Insert: $1 encryption key, $2 hash key, $3 user id, $4 group, $5 link id, $6 created,
        // $7 expires, $8 muted, $9 message id, $10 join message id.
        let id = sqlx::query_scalar(
            "INSERT INTO verify (user_hash, user_enc, group_id, challenge_hash, created_at, \
                                 expires_at, muted, message_id, join_message_id) \
             VALUES (hmac($3::text, $2::text, 'sha256'), \
                     pgp_sym_encrypt($3::text, $1::text, 'cipher-algo=aes256, s2k-mode=1'), \
                     $4, hmac($5::text, $2::text, 'sha256'), $6, $7, $8, $9, $10) \
             RETURNING id",
        )
        .bind(self.keys.encryption.expose())
        .bind(self.keys.hash.expose())
        .bind(new.user.0.to_string())
        .bind(new.group)
        .bind(new.challenge)
        .bind(new.created_at)
        .bind(new.expires_at)
        .bind(muted)
        .bind(new.message_id)
        .bind(new.join_message_id)
        .fetch_one(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(id)
    }

    /// The newest record for a member in a group, if any.
    pub async fn latest_verification(
        &self,
        user: UserId,
        group: GroupId,
    ) -> Result<Option<Verification>, StoreError> {
        // $1 encryption key, $2 hash key, $3 user id, $4 group.
        Ok(sqlx::query_as(concat!(
            "SELECT ",
            columns!(),
            " FROM verify WHERE user_hash = hmac($3::text, $2::text, 'sha256') AND group_id = $4 \
              ORDER BY id DESC LIMIT 1"
        ))
        .bind(self.keys.encryption.expose())
        .bind(self.keys.hash.expose())
        .bind(user.0.to_string())
        .bind(group)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// The record a link ID belongs to, if any.
    pub async fn verification_by_challenge(
        &self,
        challenge: &str,
    ) -> Result<Option<Verification>, StoreError> {
        if !could_exist(challenge) {
            return Ok(None);
        }
        // $1 encryption key, $2 hash key, $3 link id.
        Ok(sqlx::query_as(concat!(
            "SELECT ",
            columns!(),
            " FROM verify WHERE challenge_hash = hmac($3::text, $2::text, 'sha256')"
        ))
        .bind(self.keys.encryption.expose())
        .bind(self.keys.hash.expose())
        .bind(challenge)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// Whether the record a link ID belongs to is verified; `None` if there is no such record.
    /// Reads nothing about the member, for the public pages.
    pub async fn challenge_verified(&self, challenge: &str) -> Result<Option<bool>, StoreError> {
        if !could_exist(challenge) {
            return Ok(None);
        }
        // $1 hash key, $2 link id.
        Ok(sqlx::query_scalar(
            "SELECT verified FROM verify WHERE challenge_hash = hmac($2::text, $1::text, 'sha256')",
        )
        .bind(self.keys.hash.expose())
        .bind(challenge)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// Every record that still needs attention: not yet verified, or verified but not yet
    /// announced. Expiry is decided from these with [`Verification::is_expired`].
    pub async fn unfinished_verifications(&self) -> Result<Vec<Verification>, StoreError> {
        // $1 encryption key.
        Ok(sqlx::query_as(concat!(
            "SELECT ",
            columns!(),
            " FROM verify WHERE NOT verified OR NOT notified ORDER BY id"
        ))
        .bind(self.keys.encryption.expose())
        .fetch_all(&self.pool)
        .await?)
    }

    /// Marks the record for a link ID as verified, at `now`. A record that is already verified
    /// is left alone, so submitting the page again does not move the verified time.
    /// Returns whether a record changed.
    pub async fn mark_verified(&self, challenge: &str, now: i64) -> Result<bool, StoreError> {
        if !could_exist(challenge) {
            return Ok(false);
        }
        // $1 hash key, $2 now, $3 link id.
        let done = sqlx::query(
            "UPDATE verify SET verified = true, verified_at = $2 \
             WHERE challenge_hash = hmac($3::text, $1::text, 'sha256') AND NOT verified",
        )
        .bind(self.keys.hash.expose())
        .bind(now)
        .bind(challenge)
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// An administrator vouches for a member: verified and trusted, and their failures are
    /// forgotten, both or neither. Returns whether a record changed.
    pub async fn verify_member(
        &self,
        user: UserId,
        group: GroupId,
        now: i64,
    ) -> Result<bool, StoreError> {
        let mut transaction = self.pool.begin().await?;
        // $1 hash key, $2 now, $3 user id, $4 group.
        let done = sqlx::query(
            "UPDATE verify SET verified = true, trusted = true, verified_at = COALESCE(verified_at, $2) \
             WHERE user_hash = hmac($3::text, $1::text, 'sha256') AND group_id = $4",
        )
        .bind(self.keys.hash.expose())
        .bind(now)
        .bind(user.0.to_string())
        .bind(group)
        .execute(&mut *transaction)
        .await?;
        // $1 user id, $2 hash key, $3 group.
        sqlx::query(
            "DELETE FROM verify_attempts \
             WHERE user_hash = hmac($1::text, $2::text, 'sha256') AND group_id = $3",
        )
        .bind(user.0.to_string())
        .bind(self.keys.hash.expose())
        .bind(group)
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(done.rows_affected() > 0)
    }

    /// The records there is something to do about at `now`, oldest first, as (id, group):
    /// verified but not yet announced, or out of time. Nothing is decrypted, so one
    /// unreadable record cannot stop the rest being listed.
    pub async fn due_verifications(&self, now: i64) -> Result<Vec<(i64, GroupId)>, StoreError> {
        Ok(sqlx::query_as(
            "SELECT id, group_id FROM verify \
             WHERE (NOT verified OR NOT notified) AND (verified OR expires_at < $1) ORDER BY id",
        )
        .bind(now)
        .fetch_all(&self.pool)
        .await?)
    }

    /// One record, with the member's ID decrypted, if it still exists.
    pub async fn verification(&self, id: i64) -> Result<Option<Verification>, StoreError> {
        // $1 encryption key, $2 id.
        Ok(
            sqlx::query_as(concat!("SELECT ", columns!(), " FROM verify WHERE id = $2"))
                .bind(self.keys.encryption.expose())
                .bind(id)
                .fetch_optional(&self.pool)
                .await?,
        )
    }

    /// Takes on a verified record that has not been announced: marks it announced and forgets
    /// the member's failures, both or neither. False if there is no such record, so only one
    /// caller ever acts on it.
    pub async fn claim_success(&self, id: i64) -> Result<bool, StoreError> {
        let mut transaction = self.pool.begin().await?;
        let claimed: Option<(Vec<u8>, GroupId)> = sqlx::query_as(
            "UPDATE verify SET notified = true WHERE id = $1 AND verified AND NOT notified \
             RETURNING user_hash, group_id",
        )
        .bind(id)
        .fetch_optional(&mut *transaction)
        .await?;
        let Some((member, group)) = claimed else {
            return Ok(false);
        };
        sqlx::query("DELETE FROM verify_attempts WHERE user_hash = $1 AND group_id = $2")
            .bind(member)
            .bind(group)
            .execute(&mut *transaction)
            .await?;
        transaction.commit().await?;
        Ok(true)
    }

    /// Records whether the bot has muted the member.
    pub async fn set_muted(&self, id: i64, muted: bool) -> Result<bool, StoreError> {
        let done = sqlx::query("UPDATE verify SET muted = $2 WHERE id = $1")
            .bind(id)
            .bind(muted)
            .execute(&self.pool)
            .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Deletes a record, for instance when time has run out.
    pub async fn remove_verification(&self, id: i64) -> Result<bool, StoreError> {
        let done = sqlx::query("DELETE FROM verify WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(done.rows_affected() == 1)
    }
}
