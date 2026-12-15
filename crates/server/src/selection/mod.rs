//! A profile's stored patch selection and option values, per patch source.
//! The rules for reading them back live in [`rules`].

pub mod rules;

use std::collections::{HashMap, HashSet};

use anyhow::Context as _;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::SqlitePool;
use ts_rs::TS;

use crate::{
    AppState,
    apps::{self, App},
    error::{ApiError, ApiResult},
    metadata::{PatchInfo, VersionSummary, package_summaries},
    option_files::{self, OptionFileView},
    profiles::{self, ProfileView, VersionMode},
    sources::{PinnedBundle, pinned_bundles},
};
use rules::{OptionState, Resolved, Saved, StoredOptions, allows_file_name, changed_values, referenced_files, resolve};

type Result<T> = ApiResult<T>;

/// Everything the patch selector shows for one profile.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct ProfileSelection {
    pub app: App,
    pub profile: ProfileView,
    /// Version builds will target: the pinned one, or the recommended one
    /// if it can be had (else the best supported one that can).
    pub target_version: Option<String>,
    pub recommended_version: Option<String>,
    /// Versions the bundles name for this app, newest first.
    pub versions: Vec<VersionSummary>,
    pub sources: Vec<SourceSelection>,
    pub files: Vec<OptionFileView>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct SourceSelection {
    pub source_id: i64,
    pub source_name: String,
    /// `None` until the source's bundle is downloaded.
    pub bundle_version: Option<String>,
    pub bundle_sha256: Option<String>,
    pub resolved: Resolved,
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct SelectionUpdate {
    pub sources: Vec<SourceSelectionUpdate>,
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct SourceSelectionUpdate {
    pub source_id: i64,
    /// The bundle version the selection was made against. A save against an
    /// older bundle is refused, so patches added since aren't recorded as
    /// seen without being shown.
    pub bundle_version: String,
    /// Every patch that should be applied.
    pub selected: Vec<String>,
    /// Option values by patch name and option key. Values equal to the
    /// default are not stored.
    #[ts(type = "Record<string, Record<string, unknown>>")]
    pub options: HashMap<String, HashMap<String, Value>>,
    // Older clients only supplied the manifest version.
    #[ts(optional)]
    pub bundle_sha256: Option<String>,
}

/// What reading or saving a selection needs.
struct Context {
    app: App,
    profile: ProfileView,
    bundles: HashMap<i64, PinnedBundle>,
    files: Vec<OptionFileView>,
}

impl Context {
    async fn load(state: &AppState, profile_id: i64) -> Result<Self> {
        let profile = profiles::get(&state.db, profile_id).await?;
        let app = apps::load(&state.db, profile.app_id).await?;
        let bundles = pinned_bundles(state)
            .await?
            .into_iter()
            .map(|b| (b.source_id, b))
            .collect();
        let files = option_files::list(&state.db, profile_id).await?;
        Ok(Self {
            app,
            profile,
            bundles,
            files,
        })
    }

    /// Patches of `bundle` that apply to this app.
    fn applicable(&self, bundle: &PinnedBundle) -> Vec<PatchInfo> {
        bundle
            .meta
            .patches
            .iter()
            .filter(|p| p.applies_to(&self.app.package_name))
            .cloned()
            .collect()
    }

    fn file(&self, id: i64) -> Option<&OptionFileView> {
        self.files.iter().find(|f| f.id == id)
    }
}

async fn load_saved(db: &SqlitePool, profile: i64, source: i64) -> Result<(Saved, StoredOptions)> {
    let selected: Vec<String> =
        sqlx::query_scalar("SELECT patch_name FROM selected_patch WHERE profile_id = ? AND source_id = ?")
            .bind(profile)
            .bind(source)
            .fetch_all(db)
            .await?;
    let seen: Vec<String> =
        sqlx::query_scalar("SELECT patch_name FROM seen_patch WHERE profile_id = ? AND source_id = ?")
            .bind(profile)
            .bind(source)
            .fetch_all(db)
            .await?;
    let rows: Vec<(String, String, String)> =
        sqlx::query_as("SELECT patch_name, key, value FROM option_value WHERE profile_id = ? AND source_id = ?")
            .bind(profile)
            .bind(source)
            .fetch_all(db)
            .await?;
    let mut options: StoredOptions = HashMap::new();
    for (patch, key, value) in rows {
        // An unreadable row is treated like an absent one.
        if let Ok(v) = serde_json::from_str(&value) {
            options.entry(patch).or_default().insert(key, v);
        }
    }
    let saved = Saved {
        selected: selected.into_iter().collect(),
        seen: seen.into_iter().collect(),
    };
    Ok((saved, options))
}

pub async fn get(state: &AppState, profile_id: i64) -> Result<ProfileSelection> {
    let ctx = Context::load(state, profile_id).await?;
    let file_ids: HashSet<i64> = ctx.files.iter().map(|f| f.id).collect();

    let mut sources = Vec::new();
    let (mut recommended_version, mut versions) = (None, Vec::new());
    for &source_id in &ctx.profile.source_ids {
        let Some(bundle) = ctx.bundles.get(&source_id) else {
            let (source_name, enabled): (String, bool) =
                sqlx::query_as("SELECT name, enabled FROM patch_source WHERE id = ?")
                    .bind(source_id)
                    .fetch_one(&state.db)
                    .await?;
            if !enabled {
                continue;
            }
            sources.push(SourceSelection {
                source_id,
                source_name,
                bundle_version: None,
                bundle_sha256: None,
                resolved: Resolved::default(),
            });
            continue;
        };
        if !bundle.enabled {
            continue;
        }
        let patches = ctx.applicable(bundle);
        if recommended_version.is_none()
            && let Some(summary) = package_summaries(&patches)
                .into_iter()
                .find(|s| s.package_name == ctx.app.package_name)
        {
            recommended_version = summary.recommended_version;
            versions = summary.versions;
        }
        let (saved, stored) = load_saved(&state.db, profile_id, source_id).await?;
        let mut resolved = resolve(patches, &saved, &stored);
        flag_missing_files(&mut resolved, &file_ids);
        sources.push(SourceSelection {
            source_id,
            source_name: bundle.source_name.clone(),
            bundle_version: Some(bundle.version.clone()),
            bundle_sha256: Some(bundle.sha256.clone()),
            resolved,
        });
    }

    let target_version = match ctx.profile.version_mode {
        VersionMode::Pinned => ctx.profile.pinned_version.clone(),
        VersionMode::Recommended => {
            let available = crate::versions::Availability::load(&state.db, &ctx.app).await?;
            crate::versions::choose(
                recommended_version.as_deref(),
                &versions,
                ctx.profile.allow_experimental,
                &available,
            )
        }
    };
    Ok(ProfileSelection {
        app: ctx.app,
        profile: ctx.profile,
        target_version,
        recommended_version,
        versions,
        sources,
        files: ctx.files,
    })
}

/// Options pointing at a deleted upload fall back to the default.
fn flag_missing_files(resolved: &mut Resolved, file_ids: &HashSet<i64>) {
    for patch in &mut resolved.patches {
        for (opt, decl) in patch.options.iter_mut().zip(&patch.info.options) {
            if referenced_files(&opt.value).iter().any(|id| !file_ids.contains(id)) {
                *opt = OptionState {
                    key: opt.key.clone(),
                    value: decl.default.clone(),
                    changed: false,
                    warning: Some("the uploaded file was deleted; using the default".into()),
                };
            }
        }
    }
}

/// Saves the selection and changed options of the given sources. Rows for
/// patches the bundle no longer has are kept, so a patch that comes back
/// keeps its old choice instead of counting as new.
pub async fn save(state: &AppState, profile_id: i64, update: SelectionUpdate) -> Result<ProfileSelection> {
    let ctx = Context::load(state, profile_id).await?;
    let mut tx = state.db.begin_with("BEGIN IMMEDIATE").await?;
    for su in update.sources {
        if !ctx.profile.source_ids.contains(&su.source_id) {
            return Err(ApiError::BadRequest(format!(
                "patch source {} is not used by this profile",
                su.source_id
            )));
        }
        let bundle = ctx
            .bundles
            .get(&su.source_id)
            .ok_or_else(|| ApiError::BadRequest("that patch source has no downloaded bundle yet".into()))?;
        // Recheck the pin under the write lock. A legacy draft without a
        // digest is safe only if its version identifies one bundle.
        let current: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM patch_source s JOIN bundle b
               ON b.source_id = s.id AND b.tag = s.pinned_tag
             WHERE s.id = ?1 AND s.enabled = 1 AND b.sha256 = ?2
               AND (?3 OR NOT EXISTS (SELECT 1 FROM bundle WHERE source_id = ?1 AND version = ?4 AND sha256 != ?2)))",
        )
        .bind(su.source_id)
        .bind(&bundle.sha256)
        .bind(su.bundle_sha256.is_some())
        .bind(&su.bundle_version)
        .fetch_one(&mut *tx)
        .await?;
        if !current
            || bundle.version != su.bundle_version
            || su.bundle_sha256.as_ref().is_some_and(|sha| sha != &bundle.sha256)
        {
            return Err(ApiError::Conflict(
                "the patch bundle changed while you were editing; reload to see what's new",
            ));
        }
        let patches = ctx.applicable(bundle);
        let by_name: HashMap<&str, &PatchInfo> = patches.iter().map(|p| (p.name.as_str(), p)).collect();

        let mut selected: Vec<&str> = su.selected.iter().map(String::as_str).collect();
        selected.sort_unstable();
        selected.dedup();
        if let Some(unknown) = selected.iter().find(|n| !by_name.contains_key(*n)) {
            return Err(ApiError::BadRequest(format!("{unknown} is not a patch for this app")));
        }
        let mut stored = Vec::new();
        for (patch_name, values) in &su.options {
            let patch = by_name
                .get(patch_name.as_str())
                .ok_or_else(|| ApiError::BadRequest(format!("{patch_name} is not a patch for this app")))?;
            let bad = |e: String| ApiError::BadRequest(format!("{patch_name}: {e}"));
            for (key, value) in changed_values(patch, values).map_err(bad)? {
                let opt = patch.options.iter().find(|o| o.key == key).context("option vanished")?;
                for id in referenced_files(&value) {
                    let file = ctx
                        .file(id)
                        .ok_or_else(|| bad("that file is not uploaded to this profile".into()))?;
                    if !allows_file_name(opt, &file.original_name) {
                        let exts = opt.allowed_extensions.as_deref().unwrap_or_default().join(", ");
                        return Err(bad(format!("{} is not one of {exts}", file.original_name)));
                    }
                }
                stored.push((patch_name.clone(), key, value));
            }
        }

        // Replace the rows of patches in the current bundle; leave the rest.
        let current = serde_json::to_string(&by_name.keys().collect::<Vec<_>>()).context("encoding patch names")?;
        for sql in [
            "DELETE FROM selected_patch WHERE profile_id = ? AND source_id = ?
             AND patch_name IN (SELECT value FROM json_each(?))",
            "DELETE FROM seen_patch WHERE profile_id = ? AND source_id = ?
             AND patch_name IN (SELECT value FROM json_each(?))",
            "DELETE FROM option_value WHERE profile_id = ? AND source_id = ?
             AND patch_name IN (SELECT value FROM json_each(?))",
        ] {
            sqlx::query(sql)
                .bind(profile_id)
                .bind(su.source_id)
                .bind(&current)
                .execute(&mut *tx)
                .await?;
        }
        for name in &selected {
            sqlx::query("INSERT INTO selected_patch (profile_id, source_id, patch_name) VALUES (?, ?, ?)")
                .bind(profile_id)
                .bind(su.source_id)
                .bind(name)
                .execute(&mut *tx)
                .await?;
        }
        for name in by_name.keys() {
            sqlx::query("INSERT INTO seen_patch (profile_id, source_id, patch_name) VALUES (?, ?, ?)")
                .bind(profile_id)
                .bind(su.source_id)
                .bind(name)
                .execute(&mut *tx)
                .await?;
        }
        for (patch, key, value) in stored {
            sqlx::query(
                "INSERT INTO option_value (profile_id, source_id, patch_name, key, value) VALUES (?, ?, ?, ?, ?)",
            )
            .bind(profile_id)
            .bind(su.source_id)
            .bind(patch)
            .bind(key)
            .bind(value.to_string())
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    get(state, profile_id).await
}

/// Forgets the stored selection and options (of one source, or all), so
/// the defaults apply again.
pub async fn reset(state: &AppState, profile_id: i64, source_id: Option<i64>) -> Result<ProfileSelection> {
    profiles::get(&state.db, profile_id).await?;
    let mut tx = state.db.begin().await?;
    for sql in [
        "DELETE FROM selected_patch WHERE profile_id = ? AND (? IS NULL OR source_id = ?)",
        "DELETE FROM seen_patch WHERE profile_id = ? AND (? IS NULL OR source_id = ?)",
        "DELETE FROM option_value WHERE profile_id = ? AND (? IS NULL OR source_id = ?)",
    ] {
        sqlx::query(sql)
            .bind(profile_id)
            .bind(source_id)
            .bind(source_id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    get(state, profile_id).await
}
