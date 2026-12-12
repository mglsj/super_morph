//! Original APKs (or split-APK bundles) uploaded for an app.

use std::path::Path;

use anyhow::Context;
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::{FromRow, SqlitePool};
use tokio::io::AsyncReadExt;
use ts_rs::TS;

use crate::{
    AppState, apps,
    builds::BuildStatus,
    error::{ApiError, ApiResult},
    metadata::compare_versions,
    storage::safe_name,
};

type Result<T> = ApiResult<T>;

/// Largest APK or bundle accepted.
pub const MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// File extensions morphe-desktop patches.
pub const EXTENSIONS: [&str; 4] = ["apk", "apkm", "xapk", "apks"];

#[derive(Debug, Clone, Serialize, FromRow, TS)]
#[ts(export)]
pub struct ApkFileView {
    pub id: i64,
    pub app_id: i64,
    pub version: String,
    pub version_code: Option<i64>,
    pub min_sdk: Option<i64>,
    #[sqlx(json)]
    pub architectures: Vec<String>,
    /// A split-APK bundle (.apkm, .xapk, .apks).
    pub is_bundle: bool,
    pub original_name: String,
    pub size: i64,
    pub uploaded_at: i64,
    #[serde(skip)]
    #[ts(skip)]
    pub file_key: String,
    #[serde(skip)]
    #[ts(skip)]
    pub sha256: String,
}

macro_rules! select_apk_files {
    ($rest:literal) => {
        concat!(
            "SELECT id, app_id, version, version_code, min_sdk, architectures, is_bundle, original_name, size, ",
            "uploaded_at, file_key, sha256 FROM apk_file ",
            $rest
        )
    };
}

/// Newest version first.
pub async fn list(db: &SqlitePool, app_id: i64) -> Result<Vec<ApkFileView>> {
    let mut files: Vec<ApkFileView> = sqlx::query_as(select_apk_files!("WHERE app_id = ?"))
        .bind(app_id)
        .fetch_all(db)
        .await?;
    files.sort_by(|a, b| {
        compare_versions(&b.version, &a.version)
            .then(b.version_code.cmp(&a.version_code))
            .then(b.id.cmp(&a.id))
    });
    Ok(files)
}

pub(crate) async fn load(db: &SqlitePool, id: i64) -> Result<ApkFileView> {
    sqlx::query_as(select_apk_files!("WHERE id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(ApiError::NotFound)
}

/// The extension morphe-desktop needs to recognise the file, if supported.
pub fn extension(name: &str) -> Option<&'static str> {
    let ext = Path::new(name).extension()?.to_str()?.to_ascii_lowercase();
    EXTENSIONS.into_iter().find(|e| *e == ext)
}

/// [`extension`], or the error telling the uploader what is accepted.
pub fn upload_extension(name: &str) -> Result<&'static str> {
    extension(name).ok_or_else(|| ApiError::BadRequest(format!("upload one of: .{}", EXTENSIONS.join(", ."))))
}

/// Adds an uploaded file (at `tmp`, named with the upload's extension) to
/// the app, after checking it is the app's package.
pub async fn add(state: &AppState, app_id: i64, tmp: &Path, original_name: &str) -> Result<ApkFileView> {
    let app = apps::load(&state.db, app_id).await?;
    let ext = upload_extension(&tmp.to_string_lossy())?;
    let info = state
        .services
        .patch_tool
        .inspect(tmp)
        .await
        .map_err(|e| ApiError::BadRequest(format!("could not read {original_name}: {e:#}")))?;
    if info.package_name != app.package_name {
        return Err(ApiError::BadRequest(format!(
            "{original_name} is {}, not {}",
            info.package_name, app.package_name
        )));
    }
    let version = info
        .version_name
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| ApiError::BadRequest("the APK has no version name".into()))?;

    let (sha256, size) = hash_file(tmp).await?;
    let existing: Option<i64> = sqlx::query_scalar("SELECT id FROM apk_file WHERE app_id = ? AND sha256 = ?")
        .bind(app_id)
        .bind(&sha256)
        .fetch_optional(&state.db)
        .await?;
    if existing.is_some() {
        return Err(ApiError::Conflict("that file has already been uploaded"));
    }

    // Unique per upload, so a racing duplicate that fails below deletes only its own copy.
    let key = format!(
        "apks/{}/{}-{}-{:08x}.{ext}",
        app.package_name,
        safe_name(&version),
        &sha256[..12],
        rand::random::<u32>()
    );
    state.storage.put_file(&key, tmp).await?;
    let res = sqlx::query(
        "INSERT INTO apk_file (app_id, version, version_code, min_sdk, architectures, is_bundle, original_name,
             file_key, sha256, size, uploaded_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, unixepoch())",
    )
    .bind(app_id)
    .bind(&version)
    .bind(info.version_code)
    .bind(info.min_sdk)
    .bind(serde_json::to_string(&info.architectures).context("encoding architectures")?)
    .bind(info.is_bundle)
    .bind(original_name)
    .bind(&key)
    .bind(&sha256)
    .bind(size as i64)
    .execute(&state.db)
    .await;
    let res = match res {
        Ok(r) => r,
        Err(e) => {
            // Don't leave the stored copy behind.
            let _ = state.storage.delete(&key).await;
            return Err(e.into());
        }
    };
    load(&state.db, res.last_insert_rowid()).await
}

pub(crate) async fn hash_file(path: &Path) -> anyhow::Result<(String, u64)> {
    let mut file = tokio::fs::File::open(path).await?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    let mut size = 0u64;
    loop {
        let n = file.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        size += n as u64;
    }
    Ok((hex::encode(hasher.finalize()), size))
}

pub async fn delete(state: &AppState, id: i64) -> Result<()> {
    let file = load(&state.db, id).await?;
    let in_use: Option<i64> =
        sqlx::query_scalar("SELECT id FROM build WHERE apk_file_id = ? AND status IN (?, ?) LIMIT 1")
            .bind(id)
            .bind(BuildStatus::Queued)
            .bind(BuildStatus::Running)
            .fetch_optional(&state.db)
            .await?;
    if in_use.is_some() {
        return Err(ApiError::Conflict("a queued or running build uses this APK"));
    }
    sqlx::query("DELETE FROM apk_file WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await?;
    if let Err(e) = state.storage.delete(&file.file_key).await {
        tracing::warn!(error = ?e, key = file.file_key, "could not delete APK file");
    }
    Ok(())
}

/// Storage keys of an app's files, for cleaning up when it is deleted.
pub(crate) async fn keys_for_app(db: &SqlitePool, app_id: i64) -> Result<Vec<String>> {
    Ok(sqlx::query_scalar("SELECT file_key FROM apk_file WHERE app_id = ?")
        .bind(app_id)
        .fetch_all(db)
        .await?)
}

/// The file a build of `version` uses: the newest upload of that version,
/// or of any version when `version` is `None`.
pub(crate) async fn pick(db: &SqlitePool, app_id: i64, version: Option<&str>) -> Result<Option<ApkFileView>> {
    let files = list(db, app_id).await?;
    Ok(files.into_iter().find(|f| version.is_none_or(|v| f.version == v)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions() {
        assert_eq!(extension("YouTube 20.1.apkm"), Some("apkm"));
        assert_eq!(extension("a.APK"), Some("apk"));
        assert_eq!(extension("a.zip"), None);
        assert_eq!(extension("apk"), None);
    }
}
