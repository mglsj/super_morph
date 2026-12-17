//! Apps to patch, identified by their Android package name.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};
use ts_rs::TS;

use crate::{
    AppState, apk_files, builds,
    error::{ApiError, ApiResult},
    metadata::package_summaries,
    option_files,
    profiles::{self, ProfileView},
    sources::pinned_bundles,
    stores::Store,
};

type Result<T> = ApiResult<T>;

/// Where an app's original APKs come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, TS)]
#[serde(rename_all = "lowercase")]
#[sqlx(rename_all = "lowercase")]
#[ts(export)]
pub enum ApkSource {
    /// Only uploaded by the admin.
    Upload,
    /// Google Play (latest version only).
    Play,
    /// APKPure (older versions too).
    Apkpure,
    /// Google Play when it has the version, else APKPure.
    Auto,
}

impl ApkSource {
    /// The stores to look in, in order. Uploads are always used first.
    pub fn stores(self) -> &'static [Store] {
        match self {
            ApkSource::Upload => &[],
            ApkSource::Play => &[Store::Play],
            ApkSource::Apkpure => &[Store::Apkpure],
            ApkSource::Auto => &[Store::Play, Store::Apkpure],
        }
    }

    /// Whether Google Play is the only store, so a missing Play account is
    /// an error. With Auto, APKPure covers for it.
    pub fn requires_play(self) -> bool {
        self == ApkSource::Play
    }
}

#[derive(Debug, Clone, Serialize, FromRow, TS)]
#[ts(export)]
pub struct App {
    pub id: i64,
    pub package_name: String,
    pub name: String,
    pub icon_color: Option<String>,
    pub apk_source: ApkSource,
    /// SHA-256 of the certificate every APK of the app must be signed with.
    pub signer_sha256: Option<String>,
    /// When the stores were last asked for versions, and why that failed.
    pub checked_at: Option<i64>,
    pub check_error: Option<String>,
    /// A build has an icon taken from its APK, served at `/api/apps/<id>/icon`.
    pub has_icon: bool,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct AppView {
    #[serde(flatten)]
    #[ts(flatten)]
    pub app: App,
    pub profiles: Vec<ProfileView>,
    /// Patch bundles from the app's most recent successful build.
    pub last_patches: Option<Vec<BuiltPatch>>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct BuiltPatch {
    pub source_name: String,
    pub version: String,
    pub update_tag: Option<String>,
    pub checked: bool,
}

#[derive(FromRow)]
struct PatchReleaseRow {
    source_name: Option<String>,
    version: Option<String>,
    built_tag: Option<String>,
    pinned_tag: Option<String>,
    latest_tag: Option<String>,
    check_succeeded: bool,
}

/// Each bundle of the app's latest successful build with its source's
/// release state, in one query. A plan without bundles gives a single row of
/// NULLs, so "no successful build" (no rows) stays distinct from it.
async fn last_patches(db: &SqlitePool, app_id: i64) -> Result<Option<Vec<BuiltPatch>>> {
    let rows: Vec<PatchReleaseRow> = sqlx::query_as(
        "WITH plan AS (
           SELECT b.plan FROM build b JOIN profile p ON p.id = b.profile_id
           WHERE p.app_id = ? AND b.status = 'succeeded' ORDER BY b.finished_at DESC, b.id DESC LIMIT 1)
         SELECT json_extract(j.value, '$.source_name') AS source_name,
                json_extract(j.value, '$.version') AS version,
                -- Release tags can differ from the version in the bundle manifest.
                (SELECT bd.tag FROM bundle bd WHERE bd.source_id = s.id
                   AND bd.sha256 = json_extract(j.value, '$.sha256') ORDER BY bd.fetched_at DESC LIMIT 1) AS built_tag,
                s.pinned_tag, s.latest_tag,
                s.id IS NOT NULL AND s.last_error IS NULL AS check_succeeded
         FROM plan LEFT JOIN json_each(plan.plan, '$.bundles') j
         LEFT JOIN patch_source s ON s.id = json_extract(j.value, '$.source_id') AND s.enabled = 1
         ORDER BY j.key",
    )
    .bind(app_id)
    .fetch_all(db)
    .await?;
    if rows.is_empty() {
        return Ok(None);
    }
    let mut patches = Vec::new();
    for row in rows {
        let (Some(source_name), Some(version)) = (row.source_name, row.version) else {
            continue;
        };
        let current = row.built_tag.as_deref().unwrap_or(&version);
        let checked = row.check_succeeded && row.latest_tag.is_some();
        let update_tag = row
            .pinned_tag
            .into_iter()
            .chain(row.latest_tag)
            .filter(|t| crate::sources::compare_tags(t, current).is_gt())
            .max_by(|a, b| crate::sources::compare_tags(a, b));
        patches.push(BuiltPatch {
            source_name,
            version,
            update_tag,
            checked,
        });
    }
    Ok(Some(patches))
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct AvailablePackage {
    pub package_name: String,
    pub name: Option<String>,
    pub icon_color: Option<String>,
    pub recommended_version: Option<String>,
    pub sources: Vec<AvailableSource>,
    /// Already added as an app.
    pub added: bool,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct AvailableSource {
    pub id: i64,
    pub name: String,
    pub patch_count: usize,
}

macro_rules! select_apps {
    ($rest:literal) => {
        concat!(
            "SELECT id, package_name, name, icon_color, apk_source, signer_sha256, checked_at, check_error, \
             EXISTS (SELECT 1 FROM build b JOIN profile p ON p.id = b.profile_id \
                     WHERE p.app_id = app.id AND b.icon_key IS NOT NULL) AS has_icon \
             FROM app ",
            $rest
        )
    };
}

fn valid_package_name(p: &str) -> bool {
    let parts: Vec<&str> = p.split('.').collect();
    p.len() <= 255
        && parts.len() >= 2
        && parts.iter().all(|s| {
            let mut chars = s.chars();
            chars.next().is_some_and(|c| c.is_ascii_alphabetic())
                && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
}

/// Trims a display name and checks its length.
pub(crate) fn clean_name(name: &str, what: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(ApiError::BadRequest(format!("{what} must be 1-100 characters")));
    }
    Ok(name.to_string())
}

pub(crate) async fn load(db: &SqlitePool, id: i64) -> Result<App> {
    sqlx::query_as(select_apps!("WHERE id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(ApiError::NotFound)
}

async fn view(db: &SqlitePool, app: App, with_patches: bool) -> Result<AppView> {
    Ok(AppView {
        last_patches: if with_patches {
            last_patches(db, app.id).await?
        } else {
            None
        },
        profiles: profiles::list_for_app(db, app.id).await?,
        app,
    })
}

/// Every app with its profiles and last built patches, for the apps page.
pub async fn list(db: &SqlitePool) -> Result<Vec<AppView>> {
    list_with(db, true).await
}

/// Every app with its profiles; `last_patches` is left out (None).
pub async fn list_profiles(db: &SqlitePool) -> Result<Vec<AppView>> {
    list_with(db, false).await
}

async fn list_with(db: &SqlitePool, with_patches: bool) -> Result<Vec<AppView>> {
    let rows: Vec<App> = sqlx::query_as(select_apps!("ORDER BY name COLLATE NOCASE"))
        .fetch_all(db)
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for app in rows {
        out.push(view(db, app, with_patches).await?);
    }
    Ok(out)
}

pub async fn get(db: &SqlitePool, id: i64) -> Result<AppView> {
    view(db, load(db, id).await?, true).await
}

/// Apps the enabled patch sources have patches for.
pub async fn available(state: &AppState) -> Result<Vec<AvailablePackage>> {
    let added: HashSet<String> = sqlx::query_scalar("SELECT package_name FROM app")
        .fetch_all(&state.db)
        .await?
        .into_iter()
        .collect();
    let mut by_pkg: BTreeMap<String, AvailablePackage> = BTreeMap::new();
    for b in pinned_bundles(state).await?.into_iter().filter(|b| b.enabled) {
        for s in package_summaries(&b.meta.patches) {
            let entry = by_pkg
                .entry(s.package_name.clone())
                .or_insert_with(|| AvailablePackage {
                    added: added.contains(&s.package_name),
                    package_name: s.package_name.clone(),
                    name: s.name.clone(),
                    icon_color: s.icon_color.clone(),
                    recommended_version: s.recommended_version.clone(),
                    sources: vec![],
                });
            entry.sources.push(AvailableSource {
                id: b.source_id,
                name: b.source_name.clone(),
                patch_count: s.patch_count,
            });
        }
    }
    let mut out: Vec<_> = by_pkg.into_values().collect();
    out.sort_by_key(|p| p.name.clone().unwrap_or_else(|| p.package_name.clone()).to_lowercase());
    Ok(out)
}

/// Adds an app with a "Default" profile that uses the sources that have
/// patches for it (or every enabled source, for universal patches).
pub async fn create(state: &AppState, package_name: &str, name: Option<&str>) -> Result<AppView> {
    let package_name = package_name.trim();
    if !valid_package_name(package_name) {
        return Err(ApiError::BadRequest(
            "enter an Android package name such as com.example.app".into(),
        ));
    }
    let known = available(state)
        .await?
        .into_iter()
        .find(|p| p.package_name == package_name);
    let name = match name.filter(|n| !n.trim().is_empty()) {
        Some(n) => clean_name(n, "name")?,
        None => known
            .as_ref()
            .and_then(|k| k.name.clone())
            .unwrap_or_else(|| package_name.to_string()),
    };
    let icon_color = known.as_ref().and_then(|k| k.icon_color.clone());

    let mut tx = state.db.begin().await?;
    let res = sqlx::query(
        "INSERT INTO app (package_name, name, icon_color, created_at) VALUES (?, ?, ?, unixepoch())
         ON CONFLICT(package_name) DO NOTHING",
    )
    .bind(package_name)
    .bind(&name)
    .bind(&icon_color)
    .execute(&mut *tx)
    .await?;
    if res.rows_affected() == 0 {
        return Err(ApiError::Conflict("that app has already been added"));
    }
    let app_id = res.last_insert_rowid();
    let mut source_ids: Vec<i64> = known
        .map(|k| k.sources.iter().map(|s| s.id).collect())
        .unwrap_or_default();
    if source_ids.is_empty() {
        source_ids = sqlx::query_scalar("SELECT id FROM patch_source WHERE enabled = 1")
            .fetch_all(&mut *tx)
            .await?;
    }
    profiles::insert_default(&mut tx, app_id, &source_ids).await?;
    tx.commit().await?;
    get(&state.db, app_id).await
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct AppUpdate {
    #[ts(optional)]
    pub name: Option<String>,
    #[ts(optional)]
    pub apk_source: Option<ApkSource>,
}

pub async fn update(db: &SqlitePool, id: i64, u: AppUpdate) -> Result<AppView> {
    let app = load(db, id).await?;
    let name = match &u.name {
        Some(n) => clean_name(n, "name")?,
        None => app.name,
    };
    let source = u.apk_source.unwrap_or(app.apk_source);
    let mut tx = db.begin().await?;
    sqlx::query("UPDATE app SET name = ?, apk_source = ? WHERE id = ?")
        .bind(name)
        .bind(source)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if source != app.apk_source {
        // Versions of stores the app no longer uses would mislead targeting.
        sqlx::query("DELETE FROM store_version WHERE app_id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE app SET checked_at = NULL, check_error = NULL WHERE id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    get(db, id).await
}

/// Forgets the pinned signer; the next APK added pins its own.
pub async fn clear_signer(db: &SqlitePool, id: i64) -> Result<AppView> {
    load(db, id).await?;
    sqlx::query("UPDATE app SET signer_sha256 = NULL WHERE id = ?")
        .bind(id)
        .execute(db)
        .await?;
    get(db, id).await
}

pub async fn delete(state: &AppState, id: i64) -> Result<()> {
    load(&state.db, id).await?;
    let keys: Vec<String> = sqlx::query_scalar(
        "SELECT f.file_key FROM option_file f JOIN profile p ON p.id = f.profile_id WHERE p.app_id = ?",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    let profile_ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM profile WHERE app_id = ?")
        .bind(id)
        .fetch_all(&state.db)
        .await?;
    let builds = builds::ProfileBuilds::of(&state.db, &profile_ids).await?;
    let apks = apk_files::keys_for_app(&state.db, id).await?;
    sqlx::query("DELETE FROM app WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await?;
    option_files::delete_unreferenced(state, keys).await;
    builds.remove(state).await;
    builds::delete_files(state, apks).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_names() {
        for ok in ["com.google.android.youtube", "a.b", "org.example_app.x1"] {
            assert!(valid_package_name(ok), "{ok}");
        }
        for bad in ["", "single", "com..x", "1com.x", "com.x-y", "com. x", ".a.b"] {
            assert!(!valid_package_name(bad), "{bad}");
        }
    }
}
