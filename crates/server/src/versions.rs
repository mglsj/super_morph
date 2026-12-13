//! Which versions of an app can be built: what the patch bundles support,
//! what is stored (uploaded or downloaded), and what the app's stores offered at the last
//! check. Builds that follow the bundle's recommendation target the best
//! version that can actually be had.

use std::collections::{BTreeMap, HashSet};

use serde::Serialize;
use sqlx::SqlitePool;
use ts_rs::TS;

use crate::{
    AppState,
    apps::{self, App},
    error::ApiResult,
    metadata::{VersionSummary, compare_versions, package_summaries},
    sources::pinned_bundles,
    stores::{RemoteVersion, Store},
};

/// Where versions of an app can be had.
#[derive(Debug, Default)]
pub struct Availability {
    pub stored: HashSet<String>,
    /// Version → the app's stores offering it, in the app's store order.
    pub offered: BTreeMap<String, Vec<(Store, Option<i64>)>>,
}

impl Availability {
    pub async fn load(db: &SqlitePool, app: &App) -> ApiResult<Self> {
        let stored = sqlx::query_scalar("SELECT DISTINCT version FROM apk_file WHERE app_id = ?")
            .bind(app.id)
            .fetch_all(db)
            .await?
            .into_iter()
            .collect();
        let rows: Vec<(Store, String, Option<i64>)> =
            sqlx::query_as("SELECT store, version, version_code FROM store_version WHERE app_id = ?")
                .bind(app.id)
                .fetch_all(db)
                .await?;
        let mut offered: BTreeMap<String, Vec<(Store, Option<i64>)>> = BTreeMap::new();
        for store in app.apk_source.stores() {
            for (s, version, code) in rows.iter().filter(|r| r.0 == *store) {
                offered.entry(version.clone()).or_default().push((*s, *code));
            }
        }
        Ok(Self { stored, offered })
    }

    pub fn has(&self, version: &str) -> bool {
        self.stored.contains(version) || self.offered.contains_key(version)
    }

    /// The newest version a store offers.
    pub fn newest_offered(&self) -> Option<&str> {
        self.offered
            .keys()
            .max_by(|a, b| compare_versions(a, b))
            .map(String::as_str)
    }

    /// The newest version stored or offered by a store.
    pub fn newest(&self) -> Option<&str> {
        self.stored
            .iter()
            .chain(self.offered.keys())
            .max_by(|a, b| compare_versions(a, b))
            .map(String::as_str)
    }
}

/// The version to build when following the bundle: the recommended one if
/// it can be had, else the supported version with the most patches (newest
/// first on ties) that can. If none can, the recommended one, so the build
/// says what to upload.
pub fn choose(
    recommended: Option<&str>,
    versions: &[VersionSummary],
    allow_experimental: bool,
    available: &Availability,
) -> Option<String> {
    if let Some(r) = recommended
        && available.has(r)
    {
        return Some(r.to_string());
    }
    let mut candidates: Vec<&VersionSummary> = versions
        .iter()
        .filter(|v| allow_experimental || !v.experimental)
        .collect();
    candidates.sort_by(|a, b| {
        b.patch_count
            .cmp(&a.patch_count)
            .then(compare_versions(&b.version, &a.version))
    });
    candidates
        .into_iter()
        .find(|v| available.has(&v.version))
        .map(|v| v.version.clone())
        .or_else(|| recommended.map(Into::into))
}

/// One version of an app, for the app page.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct AppVersion {
    pub version: String,
    /// Patches that list it; 0 when the bundles don't name it.
    pub patch_count: usize,
    /// Only experimental patches list it.
    pub experimental: bool,
    pub recommended: bool,
    pub stored: bool,
    /// Stores that offered it at the last check.
    pub stores: Vec<Store>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct AppVersions {
    pub checked_at: Option<i64>,
    pub check_error: Option<String>,
    /// Newest first.
    pub versions: Vec<AppVersion>,
}

/// What the enabled bundles say about the package: the first bundle with
/// patches for it, as a profile's selection does.
async fn bundle_versions(state: &AppState, package: &str) -> ApiResult<(Option<String>, Vec<VersionSummary>)> {
    for b in pinned_bundles(state).await?.into_iter().filter(|b| b.enabled) {
        if let Some(s) = package_summaries(&b.meta.patches)
            .into_iter()
            .find(|s| s.package_name == package)
        {
            return Ok((s.recommended_version, s.versions));
        }
    }
    Ok((None, vec![]))
}

/// SHA-256 digests of the signing certificates that the enabled bundles'
/// patches expect for the package, lowercased. Empty when none say.
pub async fn expected_signers(state: &AppState, package: &str) -> ApiResult<HashSet<String>> {
    let mut known = HashSet::new();
    for b in pinned_bundles(state).await?.into_iter().filter(|b| b.enabled) {
        for patch in &b.meta.patches {
            for pkg in patch.compatible_packages.iter().flatten() {
                if pkg.package_name.as_deref() == Some(package) {
                    known.extend(pkg.signatures.iter().flatten().map(|s| s.to_ascii_lowercase()));
                }
            }
        }
    }
    Ok(known)
}

pub async fn list(state: &AppState, app_id: i64) -> ApiResult<AppVersions> {
    let app = apps::load(&state.db, app_id).await?;
    let available = Availability::load(&state.db, &app).await?;
    let (recommended, supported) = bundle_versions(state, &app.package_name).await?;

    let mut all: HashSet<&str> = supported.iter().map(|v| v.version.as_str()).collect();
    all.extend(available.stored.iter().map(String::as_str));
    all.extend(available.offered.keys().map(String::as_str));
    let mut versions: Vec<AppVersion> = all
        .into_iter()
        .map(|version| {
            let s = supported.iter().find(|v| v.version == version);
            AppVersion {
                version: version.to_string(),
                patch_count: s.map_or(0, |s| s.patch_count),
                experimental: s.is_some_and(|s| s.experimental),
                recommended: recommended.as_deref() == Some(version),
                stored: available.stored.contains(version),
                stores: available
                    .offered
                    .get(version)
                    .map(|o| o.iter().map(|(s, _)| *s).collect())
                    .unwrap_or_default(),
            }
        })
        .collect();
    versions.sort_by(|a, b| compare_versions(&b.version, &a.version));
    Ok(AppVersions {
        checked_at: app.checked_at,
        check_error: app.check_error,
        versions,
    })
}

/// Replaces what a store offers for the app.
pub async fn record_offered(db: &SqlitePool, app_id: i64, store: Store, versions: &[RemoteVersion]) -> ApiResult<()> {
    let mut tx = db.begin().await?;
    sqlx::query("DELETE FROM store_version WHERE app_id = ? AND store = ?")
        .bind(app_id)
        .bind(store)
        .execute(&mut *tx)
        .await?;
    for v in versions {
        sqlx::query(
            "INSERT OR IGNORE INTO store_version (app_id, store, version, version_code, seen_at)
             VALUES (?, ?, ?, ?, unixepoch())",
        )
        .bind(app_id)
        .bind(store)
        .bind(&v.version)
        .bind(v.version_code)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(version: &str, patch_count: usize, experimental: bool) -> VersionSummary {
        VersionSummary {
            version: version.into(),
            experimental,
            patch_count,
        }
    }

    fn offering(versions: &[&str]) -> Availability {
        Availability {
            stored: HashSet::new(),
            offered: versions
                .iter()
                .map(|v| (v.to_string(), vec![(Store::Apkpure, None)]))
                .collect(),
        }
    }

    #[test]
    fn prefers_the_recommended_version() {
        let versions = [v("3.0", 10, false), v("2.0", 10, false)];
        let got = choose(Some("2.0"), &versions, false, &offering(&["3.0", "2.0"]));
        assert_eq!(got.as_deref(), Some("2.0"));
    }

    #[test]
    fn falls_back_to_the_best_version_that_can_be_had() {
        let versions = [
            v("4.0", 12, true),
            v("3.0", 10, false),
            v("2.5", 3, false),
            v("2.0", 10, false),
        ];
        let available = offering(&["4.0", "2.5", "2.0"]);
        // 3.0 can't be had; 2.0 has more patches than 2.5.
        assert_eq!(
            choose(Some("3.0"), &versions, false, &available).as_deref(),
            Some("2.0")
        );
        // Experimental versions only when allowed.
        assert_eq!(choose(Some("3.0"), &versions, true, &available).as_deref(), Some("4.0"));
    }

    #[test]
    fn keeps_the_recommendation_when_nothing_can_be_had() {
        let versions = [v("3.0", 10, false)];
        assert_eq!(
            choose(Some("3.0"), &versions, false, &offering(&["1.0"])).as_deref(),
            Some("3.0")
        );
        assert_eq!(choose(None, &[], false, &offering(&["1.0"])), None);
    }

    #[test]
    fn uploads_count() {
        let versions = [v("3.0", 10, false), v("2.0", 9, false)];
        let mut available = Availability::default();
        available.stored.insert("2.0".into());
        assert_eq!(
            choose(Some("3.0"), &versions, false, &available).as_deref(),
            Some("2.0")
        );
    }
}
