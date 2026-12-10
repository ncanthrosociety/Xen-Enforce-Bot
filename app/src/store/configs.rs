//! Group settings: one row per group, created with defaults on first use.

use sqlx::FromRow;

use super::{GroupId, Store, StoreError};

/// Every setting of one group.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct GroupSettings {
    pub group_id: GroupId,
    pub language: String,
    pub attackmode: bool,
    pub phraseban: bool,
    pub kicknohandle: bool,
    pub kicknoicons: bool,
    pub kickblacklisted: bool,
    pub kickunverifiedmedia: bool,
    pub verifyannounce: bool,
    pub verifymute: bool,
    pub verifydelay: i32,
    pub verifyask: String,
    pub verifymessage: String,
    pub mediadelay: bool,
    pub mediadelaytime: i32,
    pub dontdeletejoinmessage: bool,
    pub max_attempts: Option<i32>,
}

// A macro, not a constant, so it can be joined into fixed query text at compile time.
macro_rules! columns {
    () => {
        "group_id, language, attackmode, phraseban, kicknohandle, kicknoicons, kickblacklisted, \
         kickunverifiedmedia, verifyannounce, verifymute, verifydelay, verifyask, verifymessage, \
         mediadelay, mediadelaytime, dontdeletejoinmessage, max_attempts"
    };
}

// Each setting has its own fixed statement: no query text is ever built from input.
macro_rules! settings_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident => $column:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name { $($variant),+ }

        impl $name {
            /// Every value, for tests and listings.
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            fn statement(self) -> &'static str {
                match self {
                    $(Self::$variant => concat!(
                        "UPDATE configs SET ", $column, " = $2 WHERE group_id = $1"
                    )),+
                }
            }
        }
    };
}

settings_enum! {
    /// A setting that is on or off.
    Flag {
        AttackMode => "attackmode",
        PhraseBan => "phraseban",
        KickNoHandle => "kicknohandle",
        KickNoIcons => "kicknoicons",
        KickBlacklisted => "kickblacklisted",
        KickUnverifiedMedia => "kickunverifiedmedia",
        VerifyAnnounce => "verifyannounce",
        VerifyMute => "verifymute",
        MediaDelay => "mediadelay",
        DontDeleteJoinMessage => "dontdeletejoinmessage",
    }
}

settings_enum! {
    /// A setting that holds text.
    TextSetting {
        Language => "language",
        VerifyAsk => "verifyask",
        VerifyMessage => "verifymessage",
    }
}

settings_enum! {
    /// A setting that holds a whole number.
    NumberSetting {
        VerifyDelay => "verifydelay",
        MediaDelayTime => "mediadelaytime",
    }
}

impl Store {
    /// The group's settings, or nothing if the group has none yet.
    pub async fn group_settings(
        &self,
        group: GroupId,
    ) -> Result<Option<GroupSettings>, StoreError> {
        Ok(sqlx::query_as(concat!(
            "SELECT ",
            columns!(),
            " FROM configs WHERE group_id = $1"
        ))
        .bind(group)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// The group's settings, creating them with the defaults the first time.
    pub async fn group_settings_or_default(
        &self,
        group: GroupId,
    ) -> Result<GroupSettings, StoreError> {
        sqlx::query("INSERT INTO configs (group_id) VALUES ($1) ON CONFLICT (group_id) DO NOTHING")
            .bind(group)
            .execute(&self.pool)
            .await?;
        Ok(sqlx::query_as(concat!(
            "SELECT ",
            columns!(),
            " FROM configs WHERE group_id = $1"
        ))
        .bind(group)
        .fetch_one(&self.pool)
        .await?)
    }

    /// Returns whether the group had settings to change.
    pub async fn set_flag(&self, group: GroupId, flag: Flag, on: bool) -> Result<bool, StoreError> {
        let done = sqlx::query(flag.statement())
            .bind(group)
            .bind(on)
            .execute(&self.pool)
            .await?;
        Ok(done.rows_affected() == 1)
    }

    pub async fn set_text(
        &self,
        group: GroupId,
        setting: TextSetting,
        value: &str,
    ) -> Result<bool, StoreError> {
        let done = sqlx::query(setting.statement())
            .bind(group)
            .bind(value)
            .execute(&self.pool)
            .await?;
        Ok(done.rows_affected() == 1)
    }

    pub async fn set_number(
        &self,
        group: GroupId,
        setting: NumberSetting,
        value: i32,
    ) -> Result<bool, StoreError> {
        let done = sqlx::query(setting.statement())
            .bind(group)
            .bind(value)
            .execute(&self.pool)
            .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Failures allowed before a permanent ban; `None` means no limit.
    pub async fn set_max_attempts(
        &self,
        group: GroupId,
        limit: Option<i32>,
    ) -> Result<bool, StoreError> {
        let done = sqlx::query("UPDATE configs SET max_attempts = $2 WHERE group_id = $1")
            .bind(group)
            .bind(limit)
            .execute(&self.pool)
            .await?;
        Ok(done.rows_affected() == 1)
    }
}
