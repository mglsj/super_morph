//! The F-Droid repo at `/repo` and the Obtainium feed at `/obtainium.json`.
//!
//! Each app's published profile contributes its last [`KEEP`] successful
//! builds. The indexes (v1 and v2, as fdroidserver writes them) are made
//! on demand, signed with the repo's own key, and kept until what they
//! list changes.

use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

use anyhow::Context;
use axum::http::HeaderMap;
use bytes::Bytes;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{FromRow, SqlitePool};
use ts_rs::TS;

use crate::{
    AppState,
    builds::{Artifact, BuildStatus},
    error::{ApiError, ApiResult},
    morphe::{BuiltApk, PatchReport},
    settings,
    signing::{self, Purpose},
};

/// Builds kept in the repo per app, newest first, so phones can roll back.
pub const KEEP: i64 = 3;
/// The index format version fdroidserver 2.x writes and clients read.
const INDEX_VERSION: i64 = 20002;
const REPO_SETTING: &str = "repo";

/// What the repo calls itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RepoSettings {
    pub name: String,
    pub description: String,
}

impl Default for RepoSettings {
    fn default() -> Self {
        Self {
            name: "SuperMorph".into(),
            description: "Apps patched with Morphe on a self-hosted SuperMorph server.".into(),
        }
    }
}

impl RepoSettings {
    fn validate(self) -> ApiResult<Self> {
        let name = self.name.trim().to_string();
        if name.is_empty() || name.chars().count() > 60 {
            return Err(ApiError::BadRequest("the repo name must be 1 to 60 characters".into()));
        }
        let description = self.description.trim().to_string();
        if description.chars().count() > 500 {
            return Err(ApiError::BadRequest(
                "the repo description is too long (500 characters at most)".into(),
            ));
        }
        Ok(Self { name, description })
    }
}

pub async fn settings(db: &SqlitePool) -> ApiResult<RepoSettings> {
    Ok(settings::read(db, REPO_SETTING).await?.unwrap_or_default())
}

pub async fn set_settings(db: &SqlitePool, s: RepoSettings) -> ApiResult<RepoSettings> {
    let s = s.validate()?;
    settings::write(db, REPO_SETTING, Some(&s)).await?;
    Ok(s)
}

/// The repo's address: `BASE_URL/repo`, else from the request's `Host`
/// (behind a proxy that keeps it) and `X-Forwarded-Proto`.
pub fn address(state: &AppState, headers: &HeaderMap) -> String {
    if let Some(base) = &state.config.base_url {
        return format!("{}/repo", base.trim_end_matches('/'));
    }
    let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    let host = header("host").unwrap_or("localhost");
    let scheme = match header("x-forwarded-proto") {
        Some("https") => "https",
        _ => "http",
    };
    format!("{scheme}://{host}/repo")
}

/// One build in the repo.
#[derive(Debug, Clone, FromRow)]
struct Published {
    build_id: i64,
    profile_id: i64,
    app_name: String,
    profile_name: String,
    artifact_key: String,
    artifact_name: String,
    sha256: String,
    size: i64,
    finished_at: i64,
    icon_key: Option<String>,
    #[sqlx(json)]
    built_apk: BuiltApk,
    #[sqlx(json(nullable))]
    report: Option<PatchReport>,
}

impl Published {
    /// fdroidserver's name for APKs: `<package>_<versionCode>.apk`.
    fn file_name(&self) -> String {
        format!("{}_{}.apk", self.built_apk.package_name, self.built_apk.version_code)
    }

    fn signer(&self) -> &str {
        self.built_apk.signers.last().map_or("", String::as_str)
    }
}

/// What the repo lists.
struct Listing {
    /// Package → its builds, newest first.
    packages: BTreeMap<String, Vec<Published>>,
    /// Published profiles that make a package another app's profile makes.
    conflicts: Vec<String>,
}

/// The builds to list. Should two apps' published profiles make the same
/// package, the one built last wins and the other is reported.
async fn published(db: &SqlitePool) -> ApiResult<Listing> {
    let rows: Vec<Published> = sqlx::query_as(
        "SELECT b.id AS build_id, p.id AS profile_id, a.name AS app_name, p.name AS profile_name,
                b.artifact_key, b.artifact_name, b.sha256, b.size, b.finished_at, b.icon_key, b.built_apk, b.report
         FROM build b JOIN profile p ON p.id = b.profile_id JOIN app a ON a.id = p.app_id
         WHERE p.publish = 1 AND p.enabled = 1 AND b.status = ?1 AND b.built_apk IS NOT NULL
           AND b.artifact_key IS NOT NULL
           AND b.id IN (SELECT id FROM build WHERE profile_id = p.id AND status = ?1 AND built_apk IS NOT NULL
                        AND artifact_key IS NOT NULL ORDER BY id DESC LIMIT ?2)
         ORDER BY b.id DESC",
    )
    .bind(BuildStatus::Succeeded)
    .bind(KEEP)
    .fetch_all(db)
    .await?;
    let mut by_package: BTreeMap<String, Vec<Published>> = BTreeMap::new();
    let mut conflicts = Vec::new();
    for row in rows {
        let list = by_package.entry(row.built_apk.package_name.clone()).or_default();
        match list.first() {
            Some(first) if first.profile_id != row.profile_id => {
                let note = format!(
                    "{} ({}) makes {} too; only {} ({}) is in the repo",
                    row.app_name, row.profile_name, row.built_apk.package_name, first.app_name, first.profile_name
                );
                if !conflicts.contains(&note) {
                    conflicts.push(note);
                }
            }
            // A rebuild whose version code couldn't be raised replaces nothing.
            _ if list
                .iter()
                .any(|p| p.built_apk.version_code == row.built_apk.version_code) => {}
            _ => list.push(row),
        }
    }
    Ok(Listing {
        packages: by_package,
        conflicts,
    })
}

/// A package in the repo, for the downloads page and Obtainium.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct RepoApp {
    pub package_name: String,
    pub name: String,
    pub profile_name: String,
    pub version_name: Option<String>,
    pub version_code: i64,
    /// Build ids in the repo, newest first.
    pub build_ids: Vec<i64>,
    /// The icon's file name, served at `/repo/icons/<icon>`.
    pub icon: Option<String>,
}

/// An app icon in the repo.
struct Icon {
    name: String,
    sha256: String,
    bytes: Bytes,
}

/// The made indexes.
pub struct RepoIndex {
    key: String,
    pub address: String,
    /// SHA-256 of the index signing certificate, lowercase hex.
    pub fingerprint: String,
    pub settings: RepoSettings,
    pub apps: Vec<RepoApp>,
    pub conflicts: Vec<String>,
    files: HashMap<&'static str, Bytes>,
    apks: HashMap<String, Artifact>,
    icons: HashMap<String, Bytes>,
}

impl RepoIndex {
    pub fn file(&self, name: &str) -> Option<Bytes> {
        self.files.get(name).cloned()
    }

    pub fn apk(&self, name: &str) -> Option<&Artifact> {
        self.apks.get(name)
    }

    /// An icon by file name (any `icons*/` folder serves the same one).
    pub fn icon(&self, name: &str) -> Option<Bytes> {
        self.icons.get(name).cloned()
    }

    /// Obtainium's import format: each app followed through this repo, its
    /// version taken from the version code, which rebuilds raise.
    pub fn obtainium(&self) -> Value {
        json!({ "apps": self.apps.iter().map(|a| self.obtainium_app(a)).collect::<Vec<_>>() })
    }

    pub fn obtainium_app(&self, app: &RepoApp) -> Value {
        let settings = json!({
            "appIdOrName": app.package_name,
            "pickHighestVersionCode": true,
            "trySelectingSuggestedVersionCode": false,
            "useVersionCodeAsOSVersion": true,
            "versionDetection": true,
        });
        json!({
            "id": app.package_name,
            "url": format!("{}?appId={}", self.address, app.package_name),
            "author": self.settings.name,
            "name": app.name,
            "installedVersion": null,
            "latestVersion": app.version_code.to_string(),
            "apkUrls": "[]",
            "preferredApkIndex": 0,
            "additionalSettings": settings.to_string(),
            "lastUpdateCheck": null,
            "pinned": false,
            "categories": [],
            "overrideSource": "FDroidRepo",
        })
    }
}

/// Addresses kept signed indexes for at once. The address comes from the
/// request when `BASE_URL` isn't set, so this bounds the signing work
/// made-up hosts can cause.
const ADDRESSES: usize = 4;

/// The indexes made for what is published now, one per address.
#[derive(Default)]
pub struct Repo {
    made: tokio::sync::Mutex<Vec<Arc<RepoIndex>>>,
}

/// Invalidate the cache and exclude index generation until the key change commits.
/// Always acquire this before the keystore creation lock, as index generation does.
pub(crate) async fn changing_key(state: &AppState) -> impl Drop + '_ {
    let mut guard = state.repo.made.lock().await;
    guard.clear();
    guard
}

/// The indexes for what is published now, made again if that changed.
pub async fn index(state: &AppState, address: &str) -> ApiResult<Arc<RepoIndex>> {
    let settings = settings(&state.db).await?;
    let listing = published(&state.db).await?;
    let listed: Vec<_> = listing
        .packages
        .values()
        .flatten()
        .map(|p| (p.build_id, &p.sha256, &p.app_name, &p.profile_name))
        .collect();
    let key = hex::encode(Sha256::digest(
        json!([settings, listed, listing.conflicts]).to_string().as_bytes(),
    ));

    let mut made = state.repo.made.lock().await;
    made.retain(|i| i.key == key);
    if let Some(i) = made.iter().find(|i| i.address == address) {
        return Ok(i.clone());
    }
    if made.len() >= ADDRESSES {
        return Err(ApiError::BadRequest(
            "too many repository addresses, configure BASE_URL on the server".into(),
        ));
    }
    let index = Arc::new(generate(state, key, address, settings, listing).await?);
    made.push(index.clone());
    Ok(index)
}

async fn generate(
    state: &AppState,
    key: String,
    address: &str,
    settings: RepoSettings,
    Listing { packages, conflicts }: Listing,
) -> ApiResult<RepoIndex> {
    let dir = tempfile::tempdir().context("making a temporary directory")?;
    let signing = signing::keystore(state, dir.path(), Purpose::Fdroid).await?;
    let fingerprint = signing::get(&state.db, Purpose::Fdroid)
        .await?
        .context("the repo key was not saved")?
        .certificate_sha256
        .to_ascii_lowercase();
    let timestamp = now_millis();

    // Each app's icon, from its newest build that has one.
    let mut icons: HashMap<String, Icon> = HashMap::new();
    for (package, list) in &packages {
        let Some(key) = list.iter().find_map(|p| p.icon_key.as_deref()) else {
            continue;
        };
        match state.storage.get_bytes(key).await {
            Ok(bytes) => {
                let sha256 = hex::encode(Sha256::digest(&bytes));
                let ext = key.rsplit_once('.').map_or("png", |(_, e)| e);
                icons.insert(
                    package.clone(),
                    Icon {
                        name: format!("{package}.{}.{ext}", &sha256[..12]),
                        sha256,
                        bytes: bytes.into(),
                    },
                );
            }
            Err(e) => tracing::warn!(error = ?e, key, "could not read an app icon"),
        }
    }

    let (v1, v2) = indexes(address, &settings, &packages, &icons, timestamp);
    let v1 = serde_json::to_vec(&v1).context("encoding index-v1.json")?;
    let v2 = serde_json::to_vec(&v2).context("encoding index-v2.json")?;
    let entry = serde_json::to_vec(&json!({
        "timestamp": timestamp,
        "version": INDEX_VERSION,
        "index": {
            "name": "/index-v2.json",
            "sha256": hex::encode(Sha256::digest(&v2)),
            "size": v2.len(),
            "numPackages": packages.len(),
        },
        "diffs": {},
    }))
    .context("encoding entry.json")?;

    let mut files: HashMap<&'static str, Bytes> = HashMap::new();
    for (name, jar, bytes) in [
        ("index-v1.json", "index-v1.jar", v1),
        ("entry.json", "entry.jar", entry),
    ] {
        let json_path = dir.path().join(name);
        let jar_path = dir.path().join(jar);
        tokio::fs::write(&json_path, &bytes).await.context("writing an index")?;
        state
            .services
            .patch_tool
            .sign_jar(&json_path, name, &jar_path, &signing)
            .await?;
        files.insert(
            jar,
            tokio::fs::read(&jar_path)
                .await
                .context("reading a signed index")?
                .into(),
        );
        files.insert(name, bytes.into());
    }
    files.insert("index-v2.json", v2.into());

    let mut apks = HashMap::new();
    let mut apps = Vec::new();
    for list in packages.values() {
        let newest = &list[0];
        apps.push(RepoApp {
            package_name: newest.built_apk.package_name.clone(),
            name: newest.app_name.clone(),
            profile_name: newest.profile_name.clone(),
            version_name: newest.built_apk.version_name.clone(),
            version_code: newest.built_apk.version_code,
            build_ids: list.iter().map(|p| p.build_id).collect(),
            icon: icons.get(&newest.built_apk.package_name).map(|i| i.name.clone()),
        });
        for p in list {
            apks.insert(
                p.file_name(),
                Artifact {
                    key: p.artifact_key.clone(),
                    name: p.artifact_name.clone(),
                },
            );
        }
    }
    tracing::info!(packages = apps.len(), "made the F-Droid repo index");
    Ok(RepoIndex {
        key,
        address: address.to_string(),
        fingerprint,
        settings,
        apps,
        conflicts,
        files,
        apks,
        icons: icons.into_values().map(|i| (i.name, i.bytes)).collect(),
    })
}

/// index-v1.json and index-v2.json.
fn indexes(
    address: &str,
    settings: &RepoSettings,
    packages: &BTreeMap<String, Vec<Published>>,
    icons: &HashMap<String, Icon>,
    timestamp: i64,
) -> (Value, Value) {
    let en = |s: &str| json!({ "en-US": s });
    let mut v1_apps = Vec::new();
    let mut v1_packages = serde_json::Map::new();
    let mut v2_packages = serde_json::Map::new();
    for (package, list) in packages {
        let newest = &list[0];
        let added = list.iter().map(|p| p.finished_at).min().unwrap_or_default() * 1000;
        let updated = newest.finished_at * 1000;
        let summary = format!(
            "{} patched with Morphe ({} profile)",
            newest.app_name, newest.profile_name
        );
        let description = match newest.report.as_ref().map(|r| &r.applied_patches) {
            Some(patches) if !patches.is_empty() => format!("Patches applied: {}.", patches.join(", ")),
            _ => summary.clone(),
        };
        v1_apps.push(json!({
            "packageName": package,
            "name": newest.app_name,
            "summary": summary,
            "description": description,
            "license": "Unknown",
            "suggestedVersionCode": newest.built_apk.version_code.to_string(),
            "suggestedVersionName": newest.built_apk.version_name,
            "added": added,
            "lastUpdated": updated,
            "localized": { "en-US": { "name": newest.app_name, "summary": summary, "description": description } },
        }));

        let mut v1_versions = Vec::new();
        let mut v2_versions = serde_json::Map::new();
        for p in list {
            let o = &p.built_apk;
            let mut v1 = json!({
                "added": p.finished_at * 1000,
                "apkName": p.file_name(),
                "hash": p.sha256,
                "hashType": "sha256",
                "packageName": package,
                "signer": p.signer(),
                "size": p.size,
                "versionCode": o.version_code,
                "uses-permission": o.permissions.iter().map(|n| json!([n, null])).collect::<Vec<_>>(),
            });
            let mut manifest = json!({
                "versionCode": o.version_code,
                "signer": { "sha256": [p.signer()] },
                "usesPermission": o.permissions.iter().map(|n| json!({ "name": n })).collect::<Vec<_>>(),
            });
            if let Some(name) = &o.version_name {
                v1["versionName"] = json!(name);
                manifest["versionName"] = json!(name);
            }
            if let Some(min) = o.min_sdk {
                let target = o.target_sdk.unwrap_or(min);
                v1["minSdkVersion"] = json!(min);
                v1["targetSdkVersion"] = json!(target);
                manifest["usesSdk"] = json!({ "minSdkVersion": min, "targetSdkVersion": target });
            }
            if !o.nativecode.is_empty() {
                v1["nativecode"] = json!(o.nativecode);
                manifest["nativecode"] = json!(o.nativecode);
            }
            v1_versions.push(v1);
            v2_versions.insert(
                p.sha256.clone(),
                json!({
                    "added": p.finished_at * 1000,
                    "file": { "name": format!("/{}", p.file_name()), "sha256": p.sha256, "size": p.size },
                    "manifest": manifest,
                }),
            );
        }
        v1_packages.insert(package.clone(), Value::Array(v1_versions));
        let mut metadata = json!({
            "added": added,
            "lastUpdated": updated,
            "name": en(&newest.app_name),
            "summary": en(&summary),
            "description": en(&description),
            "license": "Unknown",
            "preferredSigner": newest.signer(),
        });
        if let Some(icon) = icons.get(package) {
            metadata["icon"] = json!({ "en-US": {
                "name": format!("/icons/{}", icon.name),
                "sha256": icon.sha256,
                "size": icon.bytes.len(),
            }});
            if let Some(app) = v1_apps.last_mut() {
                app["icon"] = json!(icon.name);
            }
        }
        v2_packages.insert(
            package.clone(),
            json!({
                "metadata": metadata,
                "versions": v2_versions,
            }),
        );
    }
    let v1 = json!({
        "repo": {
            "timestamp": timestamp,
            "version": INDEX_VERSION,
            "name": settings.name,
            "address": address,
            "description": settings.description,
        },
        "requests": { "install": [], "uninstall": [] },
        "apps": v1_apps,
        "packages": v1_packages,
    });
    let v2 = json!({
        "repo": {
            "name": en(&settings.name),
            "description": en(&settings.description),
            "address": address,
            "timestamp": timestamp,
        },
        "packages": v2_packages,
    });
    (v1, v2)
}

fn now_millis() -> i64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(now.as_millis()).unwrap_or(i64::MAX)
}

/// How phones add the repo.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct RepoInfo {
    pub name: String,
    pub description: String,
    pub address: String,
    /// SHA-256 of the index signing certificate, uppercase hex.
    pub fingerprint: String,
    /// The address with the fingerprint: what F-Droid clients accept when pasted.
    pub share_url: String,
    /// Opens the F-Droid client's "add repository" screen.
    pub fdroid_link: String,
    /// Where Obtainium's import file is.
    pub obtainium_url: String,
    pub apps: Vec<RepoAppInfo>,
    /// Published profiles that collide on a package name.
    pub conflicts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct RepoAppInfo {
    #[serde(flatten)]
    #[ts(flatten)]
    pub app: RepoApp,
    /// Adds this app to Obtainium, followed through the repo.
    pub obtainium_link: String,
}

impl RepoIndex {
    /// How phones add the repo, for the downloads page.
    pub fn info(&self) -> RepoInfo {
        let fingerprint = self.fingerprint.to_ascii_uppercase();
        let share_url = format!("{}?fingerprint={fingerprint}", self.address);
        let fdroid_link = match share_url.split_once("://") {
            Some(("https", rest)) => format!("fdroidrepos://{rest}"),
            Some((_, rest)) => format!("fdroidrepo://{rest}"),
            None => share_url.clone(),
        };
        let base = self.address.strip_suffix("/repo").unwrap_or(&self.address);
        RepoInfo {
            name: self.settings.name.clone(),
            description: self.settings.description.clone(),
            address: self.address.clone(),
            fingerprint,
            share_url,
            fdroid_link,
            obtainium_url: format!("{base}/obtainium.json"),
            apps: self
                .apps
                .iter()
                .map(|a| RepoAppInfo {
                    app: a.clone(),
                    obtainium_link: format!(
                        "obtainium://app?url={}",
                        percent_encode(&self.obtainium_app(a).to_string())
                    ),
                })
                .collect(),
            conflicts: self.conflicts.clone(),
        }
    }
}

/// Percent-encodes everything but RFC 3986's unreserved characters.
fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_encodes_json() {
        assert_eq!(percent_encode(r#"{"a":"b c"}"#), "%7B%22a%22%3A%22b%20c%22%7D");
    }

    #[test]
    fn validates_settings() {
        let ok = RepoSettings {
            name: "  Home  ".into(),
            description: "x".into(),
        }
        .validate()
        .unwrap();
        assert_eq!(ok.name, "Home");
        assert!(
            RepoSettings {
                name: " ".into(),
                description: String::new()
            }
            .validate()
            .is_err()
        );
    }
}
