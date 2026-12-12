//! Patch sources: GitHub repos that publish Morphe `.mpp` bundles.
//!
//! Each source is pinned to one release. Refreshing records the newest
//! release and, the first time, pins and downloads it. Moving to a newer
//! release is a separate, explicit step (`apply_update`).

use std::{cmp::Ordering, sync::Arc};

use anyhow::Context;
use serde::Serialize;
use sqlx::{FromRow, SqlitePool};
use ts_rs::TS;

use crate::{
    AppState,
    error::{ApiError, ApiResult},
    github::{Release, RepoRef, pick_release},
    metadata::{BundleManifest, BundleMetadata, PackageSummary, PatchInfo, compare_versions, package_summaries},
};

pub const BUNDLE_SUFFIX: &str = ".mpp";

type Result<T> = ApiResult<T>;

#[derive(Debug, Clone, FromRow)]
struct SourceRow {
    id: i64,
    name: String,
    repo: String,
    official: bool,
    prerelease: bool,
    enabled: bool,
    pinned_signer: Option<String>,
    pinned_tag: Option<String>,
    latest_tag: Option<String>,
    last_checked_at: Option<i64>,
    last_error: Option<String>,
}

#[derive(Debug, Clone, FromRow)]
struct BundleRow {
    tag: String,
    version: String,
    signer: Option<String>,
    size: i64,
    fetched_at: i64,
    metadata: String,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct SourceView {
    pub id: i64,
    pub name: String,
    pub repo: String,
    pub official: bool,
    pub prerelease: bool,
    pub enabled: bool,
    pub pinned_signer: Option<String>,
    pub pinned_tag: Option<String>,
    pub latest_tag: Option<String>,
    pub update_available: bool,
    pub last_checked_at: Option<i64>,
    pub last_error: Option<String>,
    /// The bundle for `pinned_tag`, once downloaded.
    pub bundle: Option<BundleSummary>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct BundleSummary {
    pub tag: String,
    pub version: String,
    pub signer: Option<String>,
    pub patch_count: usize,
    pub size: i64,
    pub fetched_at: i64,
}

/// Everything the patch browser shows for a source's pinned bundle.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct BundleView {
    pub source: SourceView,
    pub manifest: Option<BundleManifest>,
    pub packages: Vec<PackageSummary>,
    pub patches: Vec<PatchInfo>,
}

/// `SELECT <source columns> FROM patch_source <rest>` as a literal SQL string.
macro_rules! select_sources {
    ($rest:literal) => {
        concat!(
            "SELECT id, name, repo, official, prerelease, enabled, pinned_signer, pinned_tag, latest_tag, ",
            "last_checked_at, last_error FROM patch_source ",
            $rest
        )
    };
}

async fn load_source(db: &SqlitePool, id: i64) -> Result<SourceRow> {
    sqlx::query_as(select_sources!("WHERE id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(ApiError::NotFound)
}

async fn load_bundle(db: &SqlitePool, source_id: i64, tag: &str) -> Result<Option<BundleRow>> {
    Ok(sqlx::query_as(
        "SELECT tag, version, signer, size, fetched_at, metadata FROM bundle WHERE source_id = ? AND tag = ?",
    )
    .bind(source_id)
    .bind(tag)
    .fetch_optional(db)
    .await?)
}

fn parse_metadata(row: &BundleRow) -> Result<BundleMetadata> {
    Ok(serde_json::from_str(&row.metadata).context("stored bundle metadata is unreadable")?)
}

async fn view(db: &SqlitePool, s: SourceRow) -> Result<SourceView> {
    let bundle = match &s.pinned_tag {
        Some(tag) => load_bundle(db, s.id, tag).await?,
        None => None,
    };
    let bundle = match bundle {
        Some(b) => Some(BundleSummary {
            patch_count: parse_metadata(&b)?.patches.len(),
            tag: b.tag,
            version: b.version,
            signer: b.signer,
            size: b.size,
            fetched_at: b.fetched_at,
        }),
        None => None,
    };
    Ok(SourceView {
        update_available: match (&s.latest_tag, &s.pinned_tag) {
            (Some(latest), Some(pinned)) => compare_tags(latest, pinned) == Ordering::Greater,
            _ => false,
        },
        id: s.id,
        name: s.name,
        repo: s.repo,
        official: s.official,
        prerelease: s.prerelease,
        enabled: s.enabled,
        pinned_signer: s.pinned_signer,
        pinned_tag: s.pinned_tag,
        latest_tag: s.latest_tag,
        last_checked_at: s.last_checked_at,
        last_error: s.last_error,
        bundle,
    })
}

pub async fn list(db: &SqlitePool) -> Result<Vec<SourceView>> {
    let rows: Vec<SourceRow> = sqlx::query_as(select_sources!("ORDER BY official DESC, name COLLATE NOCASE"))
        .fetch_all(db)
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(view(db, row).await?);
    }
    Ok(out)
}

pub async fn get(db: &SqlitePool, id: i64) -> Result<SourceView> {
    view(db, load_source(db, id).await?).await
}

fn clean_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(ApiError::BadRequest("name must be 1-100 characters".into()));
    }
    Ok(name.to_string())
}

pub async fn create(db: &SqlitePool, repo: &str, name: Option<&str>, prerelease: bool) -> Result<SourceView> {
    let repo = RepoRef::parse(repo)
        .ok_or_else(|| ApiError::BadRequest("enter a GitHub repository as owner/name or its URL".into()))?;
    let name = match name.filter(|n| !n.trim().is_empty()) {
        Some(n) => clean_name(n)?,
        None => repo.name.clone(),
    };
    let res = sqlx::query(
        "INSERT INTO patch_source (name, repo, prerelease, created_at) VALUES (?, ?, ?, unixepoch())
         ON CONFLICT(repo) DO NOTHING",
    )
    .bind(&name)
    .bind(repo.to_string())
    .bind(prerelease)
    .execute(db)
    .await?;
    if res.rows_affected() == 0 {
        return Err(ApiError::Conflict("that repository is already a patch source"));
    }
    get(db, res.last_insert_rowid()).await
}

#[derive(Debug, Default, serde::Deserialize, TS)]
#[ts(export)]
pub struct SourceUpdate {
    #[ts(optional)]
    pub name: Option<String>,
    #[ts(optional)]
    pub prerelease: Option<bool>,
    #[ts(optional)]
    pub enabled: Option<bool>,
}

pub async fn update(db: &SqlitePool, id: i64, u: SourceUpdate) -> Result<SourceView> {
    let s = load_source(db, id).await?;
    let name = match u.name.as_deref() {
        Some(n) => clean_name(n)?,
        None => s.name,
    };
    sqlx::query("UPDATE patch_source SET name = ?, prerelease = ?, enabled = ? WHERE id = ?")
        .bind(name)
        .bind(u.prerelease.unwrap_or(s.prerelease))
        .bind(u.enabled.unwrap_or(s.enabled))
        .bind(id)
        .execute(db)
        .await?;
    get(db, id).await
}

pub async fn delete(state: &AppState, id: i64) -> Result<()> {
    let _guard = state.sources_lock.lock().await;
    let s = load_source(&state.db, id).await?;
    if s.official {
        return Err(ApiError::Conflict(
            "the official Morphe source can be disabled but not deleted",
        ));
    }
    let keys: Vec<(String,)> = sqlx::query_as("SELECT file_key FROM bundle WHERE source_id = ?")
        .bind(id)
        .fetch_all(&state.db)
        .await?;
    sqlx::query("DELETE FROM patch_source WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await?;
    for (key,) in keys {
        if let Err(e) = state.storage.delete(&key).await {
            tracing::warn!(error = ?e, key, "could not delete bundle file");
        }
    }
    Ok(())
}

/// What to do about a bundle's signer, given the source's pinned signer.
#[derive(Debug, PartialEq, Eq)]
pub enum SignerCheck {
    /// Signed by the pinned key.
    Trusted,
    /// No key pinned yet: pin this one.
    PinNew(String),
    /// No key pinned and the bundle is unsigned.
    Unsigned,
}

pub fn check_signer(pinned: Option<&str>, meta: &BundleMetadata) -> std::result::Result<SignerCheck, String> {
    if let Some(err) = &meta.signature_error {
        return Err(format!("bundle signature is invalid: {err}"));
    }
    match (pinned, meta.signer.as_deref()) {
        (Some(p), Some(s)) if p == s => Ok(SignerCheck::Trusted),
        (Some(_), Some(s)) => Err(format!(
            "bundle is signed by an unexpected key ({s}); refusing to use it"
        )),
        (Some(_), None) => Err("bundle is unsigned but this source requires a signature".into()),
        (None, Some(s)) => Ok(SignerCheck::PinNew(s.to_string())),
        (None, None) => Ok(SignerCheck::Unsigned),
    }
}

/// Checks GitHub for the newest release, pins it if nothing is pinned yet,
/// and makes sure the pinned bundle is downloaded. Errors are recorded on
/// the source as `last_error`.
pub async fn refresh(state: &AppState, id: i64) -> Result<SourceView> {
    with_recorded_outcome(state, id, |s| async move { sync_with_github(state, &s).await }).await
}

/// Moves the pin to the newest release seen by the last refresh and
/// downloads it. The old pin stays if the new bundle is rejected.
pub async fn apply_update(state: &AppState, id: i64) -> Result<SourceView> {
    with_recorded_outcome(state, id, |s| async move {
        let latest = s
            .latest_tag
            .clone()
            .ok_or_else(|| ApiError::BadRequest("refresh the source first".into()))?;
        let release = state
            .services
            .github
            .release_by_tag(&s.repo, &latest)
            .await
            .map_err(upstream)?;
        ensure_bundle(state, &s, &release).await?;
        pin_tag(&state.db, s.id, &latest).await
    })
    .await
}

/// Runs `work` on the source while holding the sources lock, records its
/// result as `last_error`/`last_checked_at`, and returns the updated view.
async fn with_recorded_outcome<F, Fut>(state: &AppState, id: i64, work: F) -> Result<SourceView>
where
    F: FnOnce(SourceRow) -> Fut,
    Fut: std::future::Future<Output = Result<()>>,
{
    let _guard = state.sources_lock.lock().await;
    let source = load_source(&state.db, id).await?;
    let outcome = work(source).await;
    record_outcome(&state.db, id, &outcome).await?;
    outcome?;
    get(&state.db, id).await
}

async fn pin_tag(db: &SqlitePool, id: i64, tag: &str) -> Result<()> {
    sqlx::query("UPDATE patch_source SET pinned_tag = ? WHERE id = ?")
        .bind(tag)
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

async fn record_outcome(db: &SqlitePool, id: i64, outcome: &Result<()>) -> Result<()> {
    let error = outcome.as_ref().err().map(|e| e.to_string());
    sqlx::query("UPDATE patch_source SET last_error = ?, last_checked_at = unixepoch() WHERE id = ?")
        .bind(error)
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

fn upstream(e: anyhow::Error) -> ApiError {
    ApiError::Upstream(format!("{e:#}"))
}

async fn sync_with_github(state: &AppState, s: &SourceRow) -> Result<()> {
    let releases = state.services.github.releases(&s.repo).await.map_err(upstream)?;
    let (latest, _) = pick_release(&releases, s.prerelease, BUNDLE_SUFFIX).ok_or_else(|| {
        ApiError::Upstream(format!(
            "{} has no {}release with a {BUNDLE_SUFFIX} file",
            s.repo,
            if s.prerelease { "" } else { "stable " }
        ))
    })?;
    sqlx::query("UPDATE patch_source SET latest_tag = ? WHERE id = ?")
        .bind(&latest.tag_name)
        .bind(s.id)
        .execute(&state.db)
        .await?;

    match &s.pinned_tag {
        None => {
            ensure_bundle(state, s, latest).await?;
            pin_tag(&state.db, s.id, &latest.tag_name).await?;
        }
        Some(tag) if load_bundle(&state.db, s.id, tag).await?.is_none() => {
            let release = match releases.iter().find(|r| &r.tag_name == tag) {
                Some(r) => r.clone(),
                None => state
                    .services
                    .github
                    .release_by_tag(&s.repo, tag)
                    .await
                    .map_err(upstream)?,
            };
            ensure_bundle(state, s, &release).await?;
        }
        Some(_) => {}
    }
    Ok(())
}

/// Downloads, reads and verifies the release's bundle unless it is already
/// stored. Pins the signer on first use.
async fn ensure_bundle(state: &AppState, s: &SourceRow, release: &Release) -> Result<()> {
    if load_bundle(&state.db, s.id, &release.tag_name).await?.is_some() {
        return Ok(());
    }
    let asset = release
        .asset_ending_with(BUNDLE_SUFFIX)
        .ok_or_else(|| ApiError::Upstream(format!("release {} has no {BUNDLE_SUFFIX} file", release.tag_name)))?;

    let tmp = tempfile::Builder::new()
        .suffix(BUNDLE_SUFFIX)
        .tempfile_in(state.config.tmp_dir())
        .context("creating temp file")?;
    let downloaded = state
        .services
        .github
        .download(&asset.browser_download_url, tmp.path())
        .await
        .map_err(upstream)?;
    let meta = state.services.patch_tool.dump(tmp.path()).await.map_err(upstream)?;

    let check = check_signer(s.pinned_signer.as_deref(), &meta).map_err(ApiError::Upstream)?;
    if meta.manifest.as_ref().is_some_and(|m| m.requires_newer_patcher) {
        return Err(ApiError::Upstream(format!(
            "release {} needs a newer morphe-desktop than the one installed",
            release.tag_name
        )));
    }

    let version = meta
        .manifest
        .as_ref()
        .and_then(|m| m.version.clone())
        .unwrap_or_else(|| release.tag_name.trim_start_matches('v').to_string());
    // One file per release, so a repo reusing an asset name never overwrites a pinned bundle.
    let file_key = format!(
        "bundles/{}/{}/{}",
        s.id,
        sanitize(&release.tag_name),
        sanitize(&asset.name)
    );
    state.storage.put_file(&file_key, tmp.path()).await?;

    let mut tx = state.db.begin().await?;
    sqlx::query(
        "INSERT INTO bundle (source_id, tag, version, asset_name, file_key, sha256, size, signer, metadata, fetched_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, unixepoch())",
    )
    .bind(s.id)
    .bind(&release.tag_name)
    .bind(&version)
    .bind(&asset.name)
    .bind(&file_key)
    .bind(&downloaded.sha256)
    .bind(downloaded.size as i64)
    .bind(&meta.signer)
    .bind(serde_json::to_string(&meta).context("encoding metadata")?)
    .execute(&mut *tx)
    .await?;
    if let SignerCheck::PinNew(signer) = check {
        sqlx::query("UPDATE patch_source SET pinned_signer = ? WHERE id = ?")
            .bind(signer)
            .bind(s.id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    tracing::info!(repo = %s.repo, tag = %release.tag_name, "stored patch bundle");
    Ok(())
}

/// Orders release tags like `v2.6.0-dev.11`: numeric core first, and a
/// pre-release sorts before the plain release with the same core.
pub fn compare_tags(a: &str, b: &str) -> Ordering {
    let split = |t: &str| {
        let t = t.strip_prefix('v').unwrap_or(t);
        match t.split_once('-') {
            Some((core, pre)) => (core.to_string(), Some(pre.to_string())),
            None => (t.to_string(), None),
        }
    };
    let ((ca, pa), (cb, pb)) = (split(a), split(b));
    compare_versions(&ca, &cb).then_with(|| match (pa, pb) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(x), Some(y)) => compare_versions(&x, &y),
    })
}

/// Keeps a file name safe to use as a storage key segment.
fn sanitize(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "-_.".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// A source together with its pinned, downloaded bundle.
#[derive(Clone)]
pub struct PinnedBundle {
    pub source_id: i64,
    pub source_name: String,
    pub enabled: bool,
    pub tag: String,
    pub version: String,
    pub sha256: String,
    /// Where the .mpp file is stored.
    pub file_key: String,
    pub meta: Arc<BundleMetadata>,
}

#[derive(sqlx::FromRow)]
struct PinnedRow {
    source_id: i64,
    source_name: String,
    enabled: bool,
    bundle_id: i64,
    tag: String,
    version: String,
    sha256: String,
    file_key: String,
}

/// Every source that has its pinned bundle downloaded, official first.
pub async fn pinned_bundles(state: &AppState) -> Result<Vec<PinnedBundle>> {
    let rows: Vec<PinnedRow> = sqlx::query_as(
        "SELECT s.id AS source_id, s.name AS source_name, s.enabled, b.id AS bundle_id, b.tag, b.version, b.sha256,
                b.file_key FROM patch_source s
         JOIN bundle b ON b.source_id = s.id AND b.tag = s.pinned_tag
         ORDER BY s.official DESC, s.name COLLATE NOCASE",
    )
    .fetch_all(&state.db)
    .await?;
    // Only pinned bundles are read, so drop entries for any others.
    state
        .bundle_cache
        .lock()
        .unwrap()
        .retain(|sha, _| rows.iter().any(|r| &r.sha256 == sha));
    let mut out = Vec::with_capacity(rows.len());
    for PinnedRow {
        source_id,
        source_name,
        enabled,
        bundle_id,
        tag,
        version,
        sha256,
        file_key,
    } in rows
    {
        let cached = state.bundle_cache.lock().unwrap().get(&sha256).cloned();
        let meta = match cached {
            Some(m) => m,
            None => {
                let (json,): (String,) = sqlx::query_as("SELECT metadata FROM bundle WHERE id = ?")
                    .bind(bundle_id)
                    .fetch_one(&state.db)
                    .await?;
                let meta: BundleMetadata =
                    serde_json::from_str(&json).context("stored bundle metadata is unreadable")?;
                let meta = Arc::new(meta);
                state.bundle_cache.lock().unwrap().insert(sha256.clone(), meta.clone());
                meta
            }
        };
        out.push(PinnedBundle {
            source_id,
            source_name,
            enabled,
            tag,
            version,
            sha256,
            file_key,
            meta,
        });
    }
    Ok(out)
}

/// The pinned bundle with per-app summaries, for the patch browser.
pub async fn bundle_view(db: &SqlitePool, id: i64) -> Result<BundleView> {
    let s = load_source(db, id).await?;
    let tag = s.pinned_tag.clone().ok_or(ApiError::NotFound)?;
    let row = load_bundle(db, id, &tag).await?.ok_or(ApiError::NotFound)?;
    let meta = parse_metadata(&row)?;
    Ok(BundleView {
        packages: package_summaries(&meta.patches),
        manifest: meta.manifest,
        patches: meta.patches,
        source: view(db, s).await?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(signer: Option<&str>, error: Option<&str>) -> BundleMetadata {
        BundleMetadata {
            schema: 1,
            signer: signer.map(Into::into),
            signature_error: error.map(Into::into),
            manifest: None,
            patches: vec![],
        }
    }

    #[test]
    fn signer_rules() {
        assert_eq!(
            check_signer(Some("k"), &meta(Some("k"), None)),
            Ok(SignerCheck::Trusted)
        );
        assert!(check_signer(Some("k"), &meta(Some("other"), None)).is_err());
        assert!(check_signer(Some("k"), &meta(None, None)).is_err());
        assert_eq!(
            check_signer(None, &meta(Some("k"), None)),
            Ok(SignerCheck::PinNew("k".into()))
        );
        assert_eq!(check_signer(None, &meta(None, None)), Ok(SignerCheck::Unsigned));
        // A broken signature is never acceptable, pinned or not.
        assert!(check_signer(None, &meta(None, Some("tampered"))).is_err());
        assert!(check_signer(Some("k"), &meta(Some("k"), Some("tampered"))).is_err());
    }

    #[test]
    fn orders_release_tags() {
        assert_eq!(compare_tags("v2.6.0-dev.11", "v2.5.0"), Ordering::Greater);
        assert_eq!(compare_tags("v2.5.0", "v2.6.0-dev.11"), Ordering::Less);
        assert_eq!(compare_tags("v2.6.0", "v2.6.0-dev.11"), Ordering::Greater);
        assert_eq!(compare_tags("v2.6.0-dev.11", "v2.6.0-dev.9"), Ordering::Greater);
        assert_eq!(compare_tags("1.0", "v1.0"), Ordering::Equal);
    }

    #[test]
    fn sanitizes_file_names() {
        assert_eq!(sanitize("patches-2.5.0.mpp"), "patches-2.5.0.mpp");
        assert_eq!(sanitize("../evil name.mpp"), ".._evil_name.mpp");
    }
}
