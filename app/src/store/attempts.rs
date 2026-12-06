//! Failed verifications per member and group, for the optional attempt limit.

use super::{GroupId, Store, StoreError, UserId};

impl Store {
    /// Adds one failure and returns the new total.
    pub async fn add_failure(&self, user: UserId, group: GroupId) -> Result<i32, StoreError> {
        // $1 user id, $2 hash key, $3 group.
        Ok(sqlx::query_scalar(
            "INSERT INTO verify_attempts (user_hash, group_id, failures) \
             VALUES (hmac($1::text, $2::text, 'sha256'), $3, 1) \
             ON CONFLICT (user_hash, group_id) \
             DO UPDATE SET failures = verify_attempts.failures + 1 \
             RETURNING failures",
        )
        .bind(user.0.to_string())
        .bind(self.keys.hash.expose())
        .bind(group)
        .fetch_one(&self.pool)
        .await?)
    }

    /// Failures so far; none recorded means zero.
    pub async fn failures(&self, user: UserId, group: GroupId) -> Result<i32, StoreError> {
        // $1 user id, $2 hash key, $3 group.
        let total: Option<i32> = sqlx::query_scalar(
            "SELECT failures FROM verify_attempts \
             WHERE user_hash = hmac($1::text, $2::text, 'sha256') AND group_id = $3",
        )
        .bind(user.0.to_string())
        .bind(self.keys.hash.expose())
        .bind(group)
        .fetch_optional(&self.pool)
        .await?;
        Ok(total.unwrap_or(0))
    }

    /// Forgets a member's failures.
    pub async fn reset_failures(&self, user: UserId, group: GroupId) -> Result<(), StoreError> {
        // $1 user id, $2 hash key, $3 group.
        sqlx::query(
            "DELETE FROM verify_attempts \
             WHERE user_hash = hmac($1::text, $2::text, 'sha256') AND group_id = $3",
        )
        .bind(user.0.to_string())
        .bind(self.keys.hash.expose())
        .bind(group)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}
