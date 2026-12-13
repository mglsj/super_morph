//! Build profiles: which version and ABIs to build, and from which patch
//! sources. Each app has at least one.

use std::collections::HashMap;

use anyhow::Context;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{FromRow, Sqlite, SqlitePool, Transaction};
use ts_rs::TS;

use crate::{
    AppState, apps, builds,
    error::{ApiError, ApiResult},
    option_files,
    selection::rules::remap_markers,
};

type Result<T> = ApiResult<T>;

const DUPLICATE_NAME: &str = "this app already has a profile with that name";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub enum Abi {
    #[serde(rename = "arm64-v8a")]
    Arm64V8a,
    #[serde(rename = "armeabi-v7a")]
    ArmeabiV7a,
    #[serde(rename = "x86_64")]
    X86_64,
    #[serde(rename = "x86")]
    X86,
}

impl Abi {
    pub const ALL: [Abi; 4] = [Abi::Arm64V8a, Abi::ArmeabiV7a, Abi::X86_64, Abi::X86];

    /// The name Android and morphe-desktop use.
    pub fn as_str(self) -> &'static str {
        match self {
            Abi::Arm64V8a => "arm64-v8a",
            Abi::ArmeabiV7a => "armeabi-v7a",
            Abi::X86_64 => "x86_64",
            Abi::X86 => "x86",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, TS)]
#[serde(rename_all = "lowercase")]
#[sqlx(rename_all = "lowercase")]
#[ts(export)]
pub enum VersionMode {
    /// The version the patch bundle recommends.
    Recommended,
    /// A version chosen by the admin.
    Pinned,
}

#[derive(Debug, Clone, FromRow)]
struct ProfileRow {
    id: i64,
    app_id: i64,
    name: String,
    enabled: bool,
    version_mode: VersionMode,
    pinned_version: Option<String>,
    allow_experimental: bool,
    allow_force: bool,
    abis: String,
    publish: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct ProfileView {
    pub id: i64,
    pub app_id: i64,
    pub name: String,
    pub enabled: bool,
    pub version_mode: VersionMode,
    pub pinned_version: Option<String>,
    pub allow_experimental: bool,
    pub allow_force: bool,
    pub abis: Vec<Abi>,
    pub source_ids: Vec<i64>,
    /// Whether its builds go into the F-Droid repo; one profile per app.
    pub publish: bool,
}

macro_rules! select_profiles {
    ($rest:literal) => {
        concat!(
            "SELECT id, app_id, name, enabled, version_mode, pinned_version, allow_experimental, allow_force, abis, publish ",
            "FROM profile ",
            $rest
        )
    };
}

async fn load(db: &SqlitePool, id: i64) -> Result<ProfileRow> {
    sqlx::query_as(select_profiles!("WHERE id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(ApiError::NotFound)
}

async fn view(db: &SqlitePool, p: ProfileRow) -> Result<ProfileView> {
    let source_ids = sqlx::query_scalar(
        "SELECT ps.source_id FROM profile_source ps JOIN patch_source s ON s.id = ps.source_id
         WHERE ps.profile_id = ? ORDER BY s.official DESC, s.name COLLATE NOCASE",
    )
    .bind(p.id)
    .fetch_all(db)
    .await?;
    Ok(ProfileView {
        id: p.id,
        app_id: p.app_id,
        name: p.name,
        enabled: p.enabled,
        version_mode: p.version_mode,
        pinned_version: p.pinned_version,
        allow_experimental: p.allow_experimental,
        allow_force: p.allow_force,
        abis: serde_json::from_str(&p.abis).context("stored ABIs are unreadable")?,
        source_ids,
        publish: p.publish,
    })
}

pub async fn get(db: &SqlitePool, id: i64) -> Result<ProfileView> {
    view(db, load(db, id).await?).await
}

pub(crate) async fn list_for_app(db: &SqlitePool, app_id: i64) -> Result<Vec<ProfileView>> {
    let rows: Vec<ProfileRow> = sqlx::query_as(select_profiles!("WHERE app_id = ? ORDER BY id"))
        .bind(app_id)
        .fetch_all(db)
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(view(db, row).await?);
    }
    Ok(out)
}

async fn insert(tx: &mut Transaction<'_, Sqlite>, app_id: i64, name: &str) -> Result<i64> {
    let res = sqlx::query(
        // Published if no other profile of the app is.
        "INSERT INTO profile (app_id, name, created_at, publish)
         VALUES (?1, ?2, unixepoch(), NOT EXISTS (SELECT 1 FROM profile WHERE app_id = ?1 AND publish = 1))
         ON CONFLICT(app_id, name) DO NOTHING",
    )
    .bind(app_id)
    .bind(name)
    .execute(&mut **tx)
    .await?;
    if res.rows_affected() == 0 {
        return Err(ApiError::Conflict(DUPLICATE_NAME));
    }
    Ok(res.last_insert_rowid())
}

/// The profile a new app starts with.
pub(crate) async fn insert_default(tx: &mut Transaction<'_, Sqlite>, app_id: i64, source_ids: &[i64]) -> Result<i64> {
    let id = insert(tx, app_id, "Default").await?;
    set_sources(tx, id, source_ids).await?;
    Ok(id)
}

async fn set_sources(tx: &mut Transaction<'_, Sqlite>, profile_id: i64, source_ids: &[i64]) -> Result<()> {
    sqlx::query("DELETE FROM profile_source WHERE profile_id = ?")
        .bind(profile_id)
        .execute(&mut **tx)
        .await?;
    for id in source_ids {
        sqlx::query("INSERT OR IGNORE INTO profile_source (profile_id, source_id) VALUES (?, ?)")
            .bind(profile_id)
            .bind(id)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

/// Adds a profile, optionally copying settings, selection, options and
/// files from another profile of the same app. Without one it uses the
/// sources of the app's first profile.
pub async fn create(db: &SqlitePool, app_id: i64, name: &str, copy_from: Option<i64>) -> Result<ProfileView> {
    apps::load(db, app_id).await?;
    let name = apps::clean_name(name, "profile name")?;
    let source = match copy_from {
        Some(from) => {
            let src = load(db, from).await?;
            if src.app_id != app_id {
                return Err(ApiError::BadRequest("can only copy a profile of the same app".into()));
            }
            Some(src)
        }
        None => None,
    };
    let mut tx = db.begin().await?;
    let id = insert(&mut tx, app_id, &name).await?;
    match source {
        Some(src) => copy(&mut tx, &src, id).await?,
        None => {
            sqlx::query(
                "INSERT INTO profile_source (profile_id, source_id)
                 SELECT ?, source_id FROM profile_source
                 WHERE profile_id = (SELECT MIN(id) FROM profile WHERE app_id = ? AND id != ?)",
            )
            .bind(id)
            .bind(app_id)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    get(db, id).await
}

async fn copy(tx: &mut Transaction<'_, Sqlite>, src: &ProfileRow, to: i64) -> Result<()> {
    sqlx::query(
        "UPDATE profile SET enabled = ?, version_mode = ?, pinned_version = ?, allow_experimental = ?,
             allow_force = ?, abis = ? WHERE id = ?",
    )
    .bind(src.enabled)
    .bind(src.version_mode)
    .bind(&src.pinned_version)
    .bind(src.allow_experimental)
    .bind(src.allow_force)
    .bind(&src.abis)
    .bind(to)
    .execute(&mut **tx)
    .await?;
    for sql in [
        "INSERT INTO profile_source (profile_id, source_id) SELECT ?, source_id FROM profile_source WHERE profile_id = ?",
        "INSERT INTO selected_patch (profile_id, source_id, patch_name)
         SELECT ?, source_id, patch_name FROM selected_patch WHERE profile_id = ?",
        "INSERT INTO seen_patch (profile_id, source_id, patch_name)
         SELECT ?, source_id, patch_name FROM seen_patch WHERE profile_id = ?",
    ] {
        sqlx::query(sql).bind(to).bind(src.id).execute(&mut **tx).await?;
    }

    // Files are shared by storage key; option values are remapped to the new rows.
    let remap: HashMap<i64, i64> = option_files::copy_to(tx, src.id, to).await?;
    let values: Vec<(i64, String, String, String)> =
        sqlx::query_as("SELECT source_id, patch_name, key, value FROM option_value WHERE profile_id = ?")
            .bind(src.id)
            .fetch_all(&mut **tx)
            .await?;
    for (source_id, patch, key, value) in values {
        let value: Value = serde_json::from_str(&value).context("stored option value is unreadable")?;
        sqlx::query("INSERT INTO option_value (profile_id, source_id, patch_name, key, value) VALUES (?, ?, ?, ?, ?)")
            .bind(to)
            .bind(source_id)
            .bind(patch)
            .bind(key)
            .bind(remap_markers(value, &remap).to_string())
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

#[derive(Debug, Default, Deserialize, TS)]
#[ts(export)]
pub struct ProfileUpdate {
    #[ts(optional)]
    pub name: Option<String>,
    #[ts(optional)]
    pub enabled: Option<bool>,
    #[ts(optional)]
    pub version_mode: Option<VersionMode>,
    /// Required when `version_mode` is `pinned`.
    #[ts(optional)]
    pub pinned_version: Option<String>,
    #[ts(optional)]
    pub allow_experimental: Option<bool>,
    #[ts(optional)]
    pub allow_force: Option<bool>,
    #[ts(optional)]
    pub abis: Option<Vec<Abi>>,
    #[ts(optional)]
    pub source_ids: Option<Vec<i64>>,
    /// Turning it on turns it off for the app's other profiles.
    #[ts(optional)]
    pub publish: Option<bool>,
}

pub async fn update(db: &SqlitePool, id: i64, u: ProfileUpdate) -> Result<ProfileView> {
    let p = get(db, id).await?;
    let name = match u.name.as_deref() {
        Some(n) => apps::clean_name(n, "profile name")?,
        None => p.name,
    };
    let version_mode = u.version_mode.unwrap_or(p.version_mode);
    let pinned_version = match u.pinned_version {
        Some(v) => Some(v.trim().to_string()).filter(|v| !v.is_empty()),
        None => p.pinned_version,
    };
    if version_mode == VersionMode::Pinned && pinned_version.is_none() {
        return Err(ApiError::BadRequest("choose the version to pin".into()));
    }
    // Canonical order, without duplicates.
    let requested = u.abis.unwrap_or(p.abis);
    let abis: Vec<Abi> = Abi::ALL.into_iter().filter(|a| requested.contains(a)).collect();
    if abis.is_empty() {
        return Err(ApiError::BadRequest("keep at least one architecture".into()));
    }

    let mut tx = db.begin().await?;
    if let Some(mut ids) = u.source_ids {
        ids.sort_unstable();
        ids.dedup();
        for sid in &ids {
            let exists: Option<i64> = sqlx::query_scalar("SELECT id FROM patch_source WHERE id = ?")
                .bind(sid)
                .fetch_optional(&mut *tx)
                .await?;
            if exists.is_none() {
                return Err(ApiError::BadRequest(format!("patch source {sid} does not exist")));
            }
        }
        set_sources(&mut tx, id, &ids).await?;
    }
    if u.publish == Some(true) {
        sqlx::query("UPDATE profile SET publish = 0 WHERE app_id = ? AND id != ?")
            .bind(p.app_id)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    let res = sqlx::query(
        "UPDATE profile SET name = ?, enabled = ?, version_mode = ?, pinned_version = ?, allow_experimental = ?,
             allow_force = ?, abis = ?, publish = ? WHERE id = ?",
    )
    .bind(&name)
    .bind(u.enabled.unwrap_or(p.enabled))
    .bind(version_mode)
    .bind(&pinned_version)
    .bind(u.allow_experimental.unwrap_or(p.allow_experimental))
    .bind(u.allow_force.unwrap_or(p.allow_force))
    .bind(serde_json::to_string(&abis).context("encoding ABIs")?)
    .bind(u.publish.unwrap_or(p.publish))
    .bind(id)
    .execute(&mut *tx)
    .await;
    match res {
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => return Err(ApiError::Conflict(DUPLICATE_NAME)),
        r => r?,
    };
    tx.commit().await?;
    get(db, id).await
}

/// Deletes a profile, unless it is the app's last one.
pub async fn delete(state: &AppState, id: i64) -> Result<()> {
    let profile = load(&state.db, id).await?;
    let keys: Vec<String> = sqlx::query_scalar("SELECT file_key FROM option_file WHERE profile_id = ?")
        .bind(id)
        .fetch_all(&state.db)
        .await?;
    let builds = builds::ProfileBuilds::of(&state.db, &[id]).await?;
    // One statement, so two concurrent deletes can't remove both of the last two.
    let res = sqlx::query("DELETE FROM profile WHERE id = ? AND (SELECT COUNT(*) FROM profile WHERE app_id = ?) > 1")
        .bind(id)
        .bind(profile.app_id)
        .execute(&state.db)
        .await?;
    if res.rows_affected() == 0 {
        return Err(ApiError::Conflict("an app keeps at least one profile"));
    }
    if profile.publish {
        // The app stays in the F-Droid repo, through its first profile.
        sqlx::query(
            "UPDATE profile SET publish = 1 WHERE id = (SELECT MIN(id) FROM profile WHERE app_id = ?1)
               AND NOT EXISTS (SELECT 1 FROM profile WHERE app_id = ?1 AND publish = 1)",
        )
        .bind(profile.app_id)
        .execute(&state.db)
        .await?;
    }
    option_files::delete_unreferenced(state, keys).await;
    builds.remove(state).await;
    Ok(())
}
