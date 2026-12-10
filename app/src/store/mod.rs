//! All database access. SQL lives only in this module.

mod attempts;
mod blacklist;
mod cleanup;
mod configs;
mod expiry;
mod ids;
mod keys;
mod removals;
mod verify;

use std::time::Duration;

use sqlx::PgPool;
use sqlx::migrate::Migrator;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};

use crate::config::Settings;
use crate::crypto::Keys;

pub use blacklist::BlacklistEntry;
pub use cleanup::CleanupEntry;
pub use configs::{Flag, GroupSettings, NumberSetting, TextSetting};
pub use expiry::Expiry;
pub use ids::{GroupId, UserId};
pub use keys::{KeyCheck, KeyInit};
pub use removals::Removal;
pub use verify::{NewVerification, Verification};

static MIGRATIONS: Migrator = sqlx::migrate!("./migrations");

/// What went wrong talking to the database. Errors never carry query parameters.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("migration failed: {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),
    #[error("the keys do not match the ones this database was set up with; nothing was changed")]
    KeyMismatch,
    #[error("the database has no key check yet; run `xeb migrate` first")]
    KeyCheckMissing,
    #[error(
        "the database holds user data but no key check, so there is no way to tell which keys \
         wrote it; nothing was changed"
    )]
    UserDataWithoutKeyCheck,
}

/// A connection pool and the operations on it.
#[derive(Debug, Clone)]
pub struct Store {
    pool: PgPool,
    keys: Keys,
}

impl Store {
    /// Connects as the program's own account. Options are set field by field,
    /// so the password is never put into a URL.
    pub async fn connect(settings: &Settings) -> Result<Self, StoreError> {
        let db = &settings.database;
        let options = PgConnectOptions::new()
            .host(&db.host)
            .port(db.port)
            .database(&db.name)
            .username(&db.user)
            .password(db.password.expose());
        let pool = PgPoolOptions::new()
            .max_connections(10)
            .acquire_timeout(Duration::from_secs(5))
            .connect_with(options)
            .await?;
        let keys = Keys {
            encryption: settings.encryption_key.clone(),
            hash: settings.hash_key.clone(),
        };
        Ok(Self { pool, keys })
    }

    /// Whether the database answers. An error means it does not.
    pub async fn ping(&self) -> Result<(), StoreError> {
        sqlx::query("SELECT 1").execute(&self.pool).await?;
        Ok(())
    }

    /// Applies any migrations not yet applied, and returns how many exist.
    pub async fn migrate(&self) -> Result<usize, StoreError> {
        MIGRATIONS.run(&self.pool).await?;
        Ok(MIGRATIONS.iter().count())
    }
}
