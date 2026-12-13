//! Runtime settings, stored as JSON in the `setting` table.

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sqlx::SqlitePool;
use ts_rs::TS;

use crate::{
    error::{ApiError, ApiResult},
    stores::{PlayAccount, Store},
};

const AUTOMATION: &str = "automation";
const PLAY: &str = "play";

/// When and how the server looks for updates on its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Automation {
    /// Hours between checks; 0 turns automatic checks off.
    pub check_every_hours: u32,
    /// Apply new patch bundle releases (whose signer matches) without asking.
    pub apply_source_updates: bool,
    /// Queue builds when a profile's target version or bundles change.
    pub auto_build: bool,
}

impl Default for Automation {
    fn default() -> Self {
        Self {
            check_every_hours: 6,
            apply_source_updates: true,
            auto_build: true,
        }
    }
}

impl Automation {
    pub fn validate(&self) -> ApiResult<()> {
        if self.check_every_hours > 24 * 7 {
            return Err(ApiError::BadRequest("check at least once a week".into()));
        }
        Ok(())
    }
}

pub(crate) async fn read<T: DeserializeOwned>(db: &SqlitePool, key: &str) -> ApiResult<Option<T>> {
    let raw: Option<String> = sqlx::query_scalar("SELECT value FROM setting WHERE key = ?")
        .bind(key)
        .fetch_optional(db)
        .await?;
    // An unreadable value counts as unset.
    Ok(raw.and_then(|r| serde_json::from_str(&r).ok()))
}

pub(crate) async fn write<T: Serialize>(db: &SqlitePool, key: &str, value: Option<&T>) -> ApiResult<()> {
    match value {
        Some(v) => {
            sqlx::query(
                "INSERT INTO setting (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            )
            .bind(key)
            .bind(serde_json::to_string(v).map_err(anyhow::Error::from)?)
            .execute(db)
            .await?;
        }
        None => {
            sqlx::query("DELETE FROM setting WHERE key = ?")
                .bind(key)
                .execute(db)
                .await?;
        }
    }
    Ok(())
}

pub async fn automation(db: &SqlitePool) -> ApiResult<Automation> {
    Ok(read(db, AUTOMATION).await?.unwrap_or_default())
}

pub async fn set_automation(db: &SqlitePool, a: &Automation) -> ApiResult<()> {
    a.validate()?;
    write(db, AUTOMATION, Some(a)).await
}

/// The Google Play account, if one is set up. Its token is kept in the
/// database in plain text, like the keystore password (encrypted in step 7).
pub async fn play_account(db: &SqlitePool) -> ApiResult<Option<PlayAccount>> {
    read(db, PLAY).await
}

/// Also forgets what Play offered: another account or device sees other
/// versions, and without one Play offers nothing.
pub async fn set_play_account(db: &SqlitePool, account: Option<&PlayAccount>) -> ApiResult<()> {
    write(db, PLAY, account).await?;
    sqlx::query("DELETE FROM store_version WHERE store = ?")
        .bind(Store::Play)
        .execute(db)
        .await?;
    Ok(())
}
