//! Runtime settings, stored as JSON in the `setting` table.

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sqlx::SqlitePool;
use ts_rs::TS;

use crate::{
    error::{ApiError, ApiResult},
    secrets::Secrets,
    stores::{PlayAccount, Store},
};

const AUTOMATION: &str = "automation";
const BUILDS: &str = "builds";
pub(crate) const PLAY: &str = "play";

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

/// How builds run and how many are kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct BuildSettings {
    /// Java heap for a build (`-Xmx`), e.g. `2g` or `1536m`.
    pub java_memory: String,
    /// Longest a build may run, in minutes.
    pub timeout_minutes: u32,
    /// Builds kept per profile; older ones (and downloaded APKs no build
    /// needs) are deleted. 0 keeps everything.
    pub keep_builds: u32,
}

impl BuildSettings {
    /// Defaults: `JAVA_MEMORY` and `BUILD_TIMEOUT_MINUTES`, 5 builds kept.
    pub fn defaults(config: &crate::Config) -> Self {
        Self {
            java_memory: config.java_memory.clone(),
            timeout_minutes: u32::try_from(config.build_timeout.as_secs() / 60).unwrap_or(u32::MAX),
            keep_builds: 5,
        }
    }

    pub fn validate(&self) -> ApiResult<()> {
        let m = self.java_memory.trim();
        let (digits, unit) = m.split_at(m.len().saturating_sub(1));
        let megabytes = digits.parse::<u64>().ok().and_then(|n| match unit {
            "g" | "G" => n.checked_mul(1024),
            "m" | "M" => Some(n),
            _ => None,
        });
        match megabytes {
            Some(mb) if (512..=64 * 1024).contains(&mb) => {}
            _ => {
                return Err(ApiError::BadRequest(
                    "Java memory is a size from 512m to 64g, like 2g or 1536m".into(),
                ));
            }
        }
        if !(1..=24 * 60).contains(&self.timeout_minutes) {
            return Err(ApiError::BadRequest("the time limit is 1 minute to 24 hours".into()));
        }
        if self.keep_builds > 1000 {
            return Err(ApiError::BadRequest("keep at most 1000 builds per profile".into()));
        }
        Ok(())
    }

    pub fn timeout(&self) -> std::time::Duration {
        std::time::Duration::from_secs(u64::from(self.timeout_minutes) * 60)
    }
}

pub async fn builds(db: &SqlitePool, config: &crate::Config) -> ApiResult<BuildSettings> {
    Ok(read(db, BUILDS)
        .await?
        .unwrap_or_else(|| BuildSettings::defaults(config)))
}

pub async fn set_builds(db: &SqlitePool, b: &BuildSettings) -> ApiResult<()> {
    b.validate()?;
    let b = BuildSettings {
        java_memory: b.java_memory.trim().to_ascii_lowercase(),
        ..b.clone()
    };
    write(db, BUILDS, Some(&b)).await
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

/// The Google Play account, if one is set up (its token is stored encrypted).
pub async fn play_account(db: &SqlitePool, secrets: &Secrets) -> ApiResult<Option<PlayAccount>> {
    let Some(mut account) = read::<PlayAccount>(db, PLAY).await? else {
        return Ok(None);
    };
    account.aas_token = secrets.decrypt(&account.aas_token)?;
    Ok(Some(account))
}

/// Also forgets what Play offered: another account or device sees other
/// versions, and without one Play offers nothing.
pub async fn set_play_account(db: &SqlitePool, secrets: &Secrets, account: Option<&PlayAccount>) -> ApiResult<()> {
    let sealed = account.map(|a| PlayAccount {
        aas_token: secrets.encrypt(&a.aas_token),
        ..a.clone()
    });
    write(db, PLAY, sealed.as_ref()).await?;
    sqlx::query("DELETE FROM store_version WHERE store = ?")
        .bind(Store::Play)
        .execute(db)
        .await?;
    Ok(())
}
