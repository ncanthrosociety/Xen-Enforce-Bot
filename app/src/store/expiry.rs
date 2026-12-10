//! Removing a member whose time ran out, as one piece of work that can be abandoned.

use sqlx::{Postgres, Transaction};

use super::{Store, StoreError};

/// A record being expired. **Its row is locked**: the member cannot verify, or be challenged
/// again, until this is finished or abandoned. Nothing has changed until [`Expiry::finish`].
#[derive(Debug)]
pub struct Expiry {
    transaction: Transaction<'static, Postgres>,
    id: i64,
    /// The member's failures including this one, if they are being counted.
    pub failures: Option<i32>,
}

impl Store {
    /// Takes on a record that is unverified and out of time, noting the removal and, if
    /// asked, one more failure. `None` if there is no such record any more.
    pub async fn begin_expiry(
        &self,
        id: i64,
        now: i64,
        count_failure: bool,
    ) -> Result<Option<Expiry>, StoreError> {
        let mut transaction = self.pool.begin().await?;
        let found: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM verify WHERE id = $1 AND NOT verified AND expires_at < $2 FOR UPDATE",
        )
        .bind(id)
        .bind(now)
        .fetch_optional(&mut *transaction)
        .await?;
        if found.is_none() {
            return Ok(None);
        }
        // The member's ID is copied as it is stored, without being decrypted.
        sqlx::query(
            "INSERT INTO removals (user_hash, user_enc, group_id, cause, occurred_at) \
             SELECT user_hash, user_enc, group_id, 'VERIFYEXPIRE', $2 FROM verify WHERE id = $1",
        )
        .bind(id)
        .bind(now)
        .execute(&mut *transaction)
        .await?;
        let failures = if count_failure {
            Some(
                sqlx::query_scalar(
                    "INSERT INTO verify_attempts (user_hash, group_id, failures) \
                     SELECT user_hash, group_id, 1 FROM verify WHERE id = $1 \
                     ON CONFLICT (user_hash, group_id) \
                     DO UPDATE SET failures = verify_attempts.failures + 1 \
                     RETURNING failures",
                )
                .bind(id)
                .fetch_one(&mut *transaction)
                .await?,
            )
        } else {
            None
        };
        Ok(Some(Expiry {
            transaction,
            id,
            failures,
        }))
    }
}

impl Expiry {
    /// Deletes the record and keeps what was noted. `forget_failures` starts the member's
    /// count afresh.
    pub async fn finish(mut self, forget_failures: bool) -> Result<(), StoreError> {
        if forget_failures {
            sqlx::query(
                "DELETE FROM verify_attempts a USING verify v \
                 WHERE v.id = $1 AND a.user_hash = v.user_hash AND a.group_id = v.group_id",
            )
            .bind(self.id)
            .execute(&mut *self.transaction)
            .await?;
        }
        sqlx::query("DELETE FROM verify WHERE id = $1")
            .bind(self.id)
            .execute(&mut *self.transaction)
            .await?;
        self.transaction.commit().await?;
        Ok(())
    }

    /// Leaves everything as it was.
    pub async fn abandon(self) -> Result<(), StoreError> {
        self.transaction.rollback().await?;
        Ok(())
    }
}
