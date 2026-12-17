//! Original APKs (or split-APK bundles) of an app: uploaded, or
//! downloaded from a store. All must carry the app's pinned signer.

use std::{
    collections::{BTreeSet, HashSet},
    path::Path,
};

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
    stores::Store,
    versions,
};

type Result<T> = ApiResult<T>;

/// Largest APK or bundle accepted.
pub const MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// File extensions morphe-desktop patches.
pub const EXTENSIONS: [&str; 4] = ["apk", "apkm", "xapk", "apks"];

/// Where an APK came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type, TS)]
#[serde(rename_all = "lowercase")]
#[sqlx(rename_all = "lowercase")]
#[ts(export)]
pub enum ApkOrigin {
    Upload,
    Play,
    Apkpure,
}

impl From<Store> for ApkOrigin {
    fn from(s: Store) -> Self {
        match s {
            Store::Play => ApkOrigin::Play,
            Store::Apkpure => ApkOrigin::Apkpure,
        }
    }
}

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
    pub origin: ApkOrigin,
    /// Signing certificate SHA-256s, oldest first.
    #[sqlx(json)]
    pub signers: Vec<String>,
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
            "uploaded_at, origin, signers, file_key, sha256 FROM apk_file ",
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

/// Adds a file (at `tmp`, named with its extension) to the app, after
/// checking it is the app's package and carries the app's signer. The
/// first APK of an app pins its signer.
pub async fn add(
    state: &AppState,
    app_id: i64,
    tmp: &Path,
    original_name: &str,
    origin: ApkOrigin,
    expected_version: Option<&str>,
) -> Result<ApkFileView> {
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
    if let Some(expected) = expected_version.filter(|e| *e != version) {
        return Err(ApiError::BadRequest(format!(
            "{original_name} is version {version}, not {expected}"
        )));
    }
    let known = versions::expected_signers(state, &app.package_name).await?;
    if let Err(e) = check_signer(&app, &info.signers, &known, original_name) {
        if let Err(err) = crate::notifications::put(
            state,
            &format!("signer:{}", app.id),
            "signer",
            &format!("{} signature check failed", app.name),
            "Verify the APK and signing certificate",
            &format!("/apps/{}", app.id),
            true,
        )
        .await
        {
            tracing::warn!(error = ?err, "could not record the signer notice");
        }
        return Err(e);
    }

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
    let res = async {
        // The pin and the APK that set it are saved together.
        let mut tx = state.db.begin().await?;
        pin_signer(&mut tx, app.id, &info.signers, original_name).await?;
        let res = sqlx::query(
            "INSERT INTO apk_file (app_id, version, version_code, min_sdk, architectures, is_bundle, original_name,
             file_key, sha256, size, origin, signers, uploaded_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, unixepoch())",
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
        .bind(origin)
        .bind(serde_json::to_string(&info.signers).context("encoding signers")?)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok::<_, ApiError>(res)
    }
    .await;
    let res = match res {
        Ok(r) => r,
        Err(e) => {
            // Don't leave the stored copy behind.
            let _ = state.storage.delete(&key).await;
            return Err(e);
        }
    };
    if let Err(e) = crate::notifications::clear(state, &format!("signer:{}", app.id)).await {
        tracing::warn!(error = ?e, "could not clear the signer notice");
    }
    load(&state.db, res.last_insert_rowid()).await
}

/// The APK must be signed with the app's pinned certificate (an APK
/// whose key was rotated lists the old one in its lineage). Checked before
/// storing; [`pin_signer`] checks again when saving. The first APK, which
/// sets the pin, must carry a certificate the patches expect for the app
/// (`known`), when they name any.
fn check_signer(app: &apps::App, signers: &[String], known: &HashSet<String>, name: &str) -> Result<()> {
    let Some(current) = signers.last() else {
        return Err(ApiError::BadRequest(format!("{name} is not signed")));
    };
    match &app.signer_sha256 {
        Some(pin) if !signers.contains(pin) => Err(ApiError::BadRequest(format!(
            "{name} is signed with a different key ({}…) than earlier APKs of this app ({}…). \
             If the developer really changed keys, clear the app's signer and try again.",
            &current[..current.len().min(16)],
            &pin[..pin.len().min(16)]
        ))),
        None if !known.is_empty() && !signers.iter().any(|s| known.contains(s)) => Err(ApiError::BadRequest(format!(
            "{name} is signed with a key ({}…) that the patches don't expect for this app, so it isn't the \
                 developer's genuine APK",
            &current[..current.len().min(16)]
        ))),
        _ => Ok(()),
    }
}

/// Without a pin, the APK's current certificate becomes the pin. Run in the
/// transaction that saves the APK, so a failed save leaves no pin behind.
async fn pin_signer(tx: &mut sqlx::SqliteConnection, app_id: i64, signers: &[String], name: &str) -> Result<()> {
    let Some(current) = signers.last() else {
        return Err(ApiError::BadRequest(format!("{name} is not signed")));
    };
    sqlx::query("UPDATE app SET signer_sha256 = ? WHERE id = ? AND signer_sha256 IS NULL")
        .bind(current)
        .bind(app_id)
        .execute(&mut *tx)
        .await?;
    // The pin may have been set (or changed) since the first check.
    let pin: Option<String> = sqlx::query_scalar("SELECT signer_sha256 FROM app WHERE id = ?")
        .bind(app_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ApiError::NotFound)?;
    if pin.as_deref().is_some_and(|p| !signers.iter().any(|s| s == p)) {
        return Err(ApiError::BadRequest(format!(
            "{name} is signed with a different key than earlier APKs of this app"
        )));
    }
    Ok(())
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
    // Check under the same write lock as the delete. Otherwise ON DELETE
    // SET NULL can silently change a queued build's requested input.
    let deleted = sqlx::query(
        "DELETE FROM apk_file WHERE id = ?1 AND file_key = ?2
         AND NOT EXISTS (SELECT 1 FROM build WHERE apk_file_id = ?1 AND status IN (?3, ?4))",
    )
    .bind(id)
    .bind(&file.file_key)
    .bind(BuildStatus::Queued)
    .bind(BuildStatus::Running)
    .execute(&state.db)
    .await?;
    if deleted.rows_affected() == 0 {
        return Err(ApiError::Conflict(
            "a queued or running build uses this APK or the file changed",
        ));
    }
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
/// or of any version when `version` is `None`. Of several builds of the
/// version, one with a version code in `wanted` (what the patches pin) wins.
pub(crate) async fn pick(
    db: &SqlitePool,
    app_id: i64,
    version: Option<&str>,
    wanted: &BTreeSet<i64>,
) -> Result<Option<ApkFileView>> {
    let files: Vec<_> = list(db, app_id)
        .await?
        .into_iter()
        .filter(|f| version.is_none_or(|v| f.version == v))
        .collect();
    let wanted_one = files
        .iter()
        .position(|f| f.version_code.is_some_and(|c| wanted.contains(&c)));
    Ok(files.into_iter().nth(wanted_one.unwrap_or(0)))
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
