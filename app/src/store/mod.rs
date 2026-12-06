//! All database access. SQL lives only in this module.

mod configs;
mod ids;

use std::time::Duration;

use sqlx::PgPool;
use sqlx::migrate::Migrator;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};

use crate::config::Settings;

pub use configs::{Flag, GroupSettings, NumberSetting, TextSetting};
pub use ids::{GroupId, UserId};

static MIGRATIONS: Migrator = sqlx::migrate!("./migrations");

/// What went wrong talking to the database. Errors never carry query parameters.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("migration failed: {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),
}

/// A connection pool and the operations on it.
#[derive(Debug, Clone)]
pub struct Store {
    pool: PgPool,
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
        Ok(Self { pool })
    }

    /// Applies any migrations not yet applied, and returns how many exist.
    pub async fn migrate(&self) -> Result<usize, StoreError> {
        MIGRATIONS.run(&self.pool).await?;
        Ok(MIGRATIONS.iter().count())
    }
}
