//! Bot replies that are deleted a little while after they are sent.

use sqlx::FromRow;

use super::{GroupId, Store, StoreError};

/// A message waiting to be deleted.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct CleanupEntry {
    pub id: i64,
    pub group_id: GroupId,
    pub message_id: i64,
}

impl Store {
    /// Queues a message for deletion `lifetime_seconds` after `now`.
    pub async fn schedule_cleanup(
        &self,
        group: GroupId,
        message_id: i64,
        now: i64,
        lifetime_seconds: i32,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO cleanup (group_id, message_id, created_at, lifetime_seconds) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(group)
        .bind(message_id)
        .bind(now)
        .bind(lifetime_seconds)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Entries whose lifetime has passed, oldest first. An entry is due once `now` is later
    /// than its creation time plus its lifetime.
    pub async fn due_cleanups(&self, now: i64) -> Result<Vec<CleanupEntry>, StoreError> {
        Ok(sqlx::query_as(
            "SELECT id, group_id, message_id FROM cleanup \
             WHERE created_at + lifetime_seconds < $1 ORDER BY id",
        )
        .bind(now)
        .fetch_all(&self.pool)
        .await?)
    }

    /// Forgets an entry, once its message has been deleted.
    pub async fn delete_cleanup(&self, id: i64) -> Result<bool, StoreError> {
        let done = sqlx::query("DELETE FROM cleanup WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(done.rows_affected() == 1)
    }
}
