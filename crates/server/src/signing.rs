//! Signing keys, each created the first time it is needed or uploaded: one
//! for every patched APK (replacing it breaks updates of installed apps) and
//! one for the F-Droid repo index (its fingerprint is how phones trust the
//! repo).

use std::path::Path;

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use ts_rs::TS;

use crate::{
    AppState,
    error::{ApiError, ApiResult},
    morphe::Signing,
};

const ALIAS: &str = "SuperMorph";

/// What a key signs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Purpose {
    Apk,
    Fdroid,
}

impl Purpose {
    fn as_str(self) -> &'static str {
        match self {
            Purpose::Apk => "apk",
            Purpose::Fdroid => "fdroid",
        }
    }

    fn storage_key(self) -> String {
        format!("keystores/{self}.keystore")
    }

    /// Where an uploaded keystore is kept: named by its certificate, so a
    /// replacement never overwrites the file in use.
    fn uploaded_key(self, certificate_sha256: &str) -> String {
        format!(
            "keystores/{self}-{}.keystore",
            &certificate_sha256[..12.min(certificate_sha256.len())]
        )
    }
}

/// Serializes creating keys, so two callers can't both make one.
static CREATING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Debug, Clone, Serialize, sqlx::FromRow, TS)]
#[ts(export)]
pub struct KeystoreView {
    pub alias: String,
    /// SHA-256 of the signing certificate: what Android and Obtainium compare.
    pub certificate_sha256: String,
    pub created_at: i64,
    pub backed_up_at: Option<i64>,
}

/// The keystore for `purpose`, if one has been created.
pub async fn get(db: &SqlitePool, purpose: Purpose) -> ApiResult<Option<KeystoreView>> {
    Ok(
        sqlx::query_as("SELECT alias, certificate_sha256, created_at, backed_up_at FROM keystore WHERE purpose = ?")
            .bind(purpose.as_str())
            .fetch_optional(db)
            .await?,
    )
}

/// Writes the keystore for `purpose` into `dir`, creating it first if
/// there is none.
pub(crate) async fn keystore(state: &AppState, dir: &Path, purpose: Purpose) -> anyhow::Result<Signing> {
    let keystore = dir.join(format!("{}.keystore", purpose.as_str()));
    let find = || {
        sqlx::query_as::<_, (String, String, String, Option<String>)>(
            "SELECT file_key, alias, password, key_password FROM keystore WHERE purpose = ?",
        )
        .bind(purpose.as_str())
        .fetch_optional(&state.db)
    };
    let mut row = find().await?;
    let _creating = match row {
        Some(_) => None,
        None => {
            let guard = CREATING.lock().await;
            // Another caller may have made it while this one waited.
            row = find().await?;
            Some(guard)
        }
    };
    let (alias, password, key_password) = match row {
        Some((key, alias, password, key_password)) => {
            state.storage.get_to_file(&key, &keystore).await?;
            let key_password = key_password.map(|k| state.secrets.decrypt(&k)).transpose()?;
            (alias, state.secrets.decrypt(&password)?, key_password)
        }
        None => {
            let password = state.config.keystore_password.clone().unwrap_or_else(random_password);
            let made = state
                .services
                .patch_tool
                .new_keystore(&keystore, ALIAS, &password)
                .await?;
            let key = purpose.storage_key();
            state.storage.put_file(&key, &keystore).await?;
            sqlx::query(
                "INSERT INTO keystore (purpose, file_key, alias, password, certificate_sha256, created_at)
                 VALUES (?, ?, ?, ?, ?, unixepoch())",
            )
            .bind(purpose.as_str())
            .bind(&key)
            .bind(ALIAS)
            .bind(state.secrets.encrypt(&password))
            .bind(&made.certificate_sha256)
            .execute(&state.db)
            .await?;
            tracing::info!(
                purpose = purpose.as_str(),
                certificate = made.certificate_sha256,
                "created a signing keystore"
            );
            (ALIAS.to_string(), password, None)
        }
    };
    Ok(Signing {
        keystore,
        alias,
        password,
        key_password,
    })
}

fn random_password() -> String {
    let mut bytes = [0u8; 24];
    rand::fill(&mut bytes);
    hex::encode(bytes)
}

impl std::fmt::Display for Purpose {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Largest keystore accepted.
pub const MAX_KEYSTORE_BYTES: usize = 1024 * 1024;

/// An uploaded keystore and how to open it.
pub struct Upload {
    pub bytes: Vec<u8>,
    pub password: String,
    /// The key's password, when it isn't the keystore's.
    pub key_password: Option<String>,
    /// The key to use; empty picks the keystore's only key.
    pub alias: String,
}

/// Replaces the key for `purpose` with an uploaded one, after checking it
/// signs. Builds sign with it from then on; for the repo, the fingerprint
/// phones pinned changes.
pub async fn replace(state: &AppState, purpose: Purpose, upload: Upload) -> ApiResult<KeystoreView> {
    if upload.bytes.is_empty() || upload.bytes.len() > MAX_KEYSTORE_BYTES {
        return Err(ApiError::BadRequest(
            "the keystore must be a file of at most 1 MB".into(),
        ));
    }
    if upload.password.is_empty() {
        return Err(ApiError::BadRequest("enter the keystore's password".into()));
    }
    let dir = tempfile::tempdir_in(state.config.tmp_dir()).map_err(anyhow::Error::from)?;
    let path = dir.path().join("upload.keystore");
    tokio::fs::write(&path, &upload.bytes)
        .await
        .map_err(anyhow::Error::from)?;
    let key_password = upload.key_password.filter(|k| !k.is_empty());
    let checked = state
        .services
        .patch_tool
        .check_keystore(&Signing {
            keystore: path.clone(),
            alias: upload.alias.trim().to_string(),
            password: upload.password.clone(),
            key_password: key_password.clone(),
        })
        .await
        .map_err(|e| ApiError::BadRequest(format!("{e:#}")))?;
    // F-Droid clients check the index's JAR signature as SHA256withRSA.
    if purpose == Purpose::Fdroid && checked.key_algorithm != "RSA" {
        return Err(ApiError::BadRequest(format!(
            "the repo key must be an RSA key (this one is {})",
            checked.key_algorithm
        )));
    }

    let _repo = match purpose {
        Purpose::Fdroid => Some(crate::repo::changing_key(state).await),
        Purpose::Apk => None,
    };
    let _creating = CREATING.lock().await;
    let old: Option<String> = sqlx::query_scalar("SELECT file_key FROM keystore WHERE purpose = ?")
        .bind(purpose.as_str())
        .fetch_optional(&state.db)
        .await?;
    let key = purpose.uploaded_key(&checked.certificate_sha256);
    state.storage.put_file(&key, &path).await?;
    // Uploaded, so the admin has a copy: counts as backed up.
    sqlx::query(
        "INSERT INTO keystore (purpose, file_key, alias, password, key_password, certificate_sha256, created_at, backed_up_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, unixepoch(), unixepoch())
         ON CONFLICT(purpose) DO UPDATE SET file_key = ?2, alias = ?3, password = ?4, key_password = ?5,
             certificate_sha256 = ?6, created_at = unixepoch(), backed_up_at = unixepoch()",
    )
    .bind(purpose.as_str())
    .bind(&key)
    .bind(&checked.alias)
    .bind(state.secrets.encrypt(&upload.password))
    .bind(key_password.as_deref().map(|k| state.secrets.encrypt(k)))
    .bind(&checked.certificate_sha256)
    .execute(&state.db)
    .await?;
    if let Some(old) = old.filter(|o| *o != key)
        && let Err(e) = state.storage.delete(&old).await
    {
        tracing::warn!(error = ?e, key = old, "could not delete the replaced keystore");
    }
    tracing::info!(
        purpose = purpose.as_str(),
        certificate = checked.certificate_sha256,
        "replaced a signing keystore"
    );
    get(&state.db, purpose).await?.ok_or(ApiError::NotFound)
}

/// How to open an exported keystore.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct KeystoreSecret {
    pub alias: String,
    pub password: String,
    /// Set when the key has its own password.
    pub key_password: Option<String>,
}

/// The keystore file for `purpose`; marks it backed up.
pub async fn export_file(state: &AppState, purpose: Purpose) -> ApiResult<Vec<u8>> {
    let key: String = sqlx::query_scalar("SELECT file_key FROM keystore WHERE purpose = ?")
        .bind(purpose.as_str())
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound)?;
    let bytes = state.storage.get_bytes(&key).await?;
    sqlx::query("UPDATE keystore SET backed_up_at = unixepoch() WHERE purpose = ?")
        .bind(purpose.as_str())
        .execute(&state.db)
        .await?;
    Ok(bytes)
}

/// The alias and passwords of the keystore for `purpose`.
pub async fn secret(state: &AppState, purpose: Purpose) -> ApiResult<KeystoreSecret> {
    let (alias, password, key_password): (String, String, Option<String>) =
        sqlx::query_as("SELECT alias, password, key_password FROM keystore WHERE purpose = ?")
            .bind(purpose.as_str())
            .fetch_optional(&state.db)
            .await?
            .ok_or(ApiError::NotFound)?;
    Ok(KeystoreSecret {
        alias,
        password: state.secrets.decrypt(&password)?,
        key_password: key_password.map(|k| state.secrets.decrypt(&k)).transpose()?,
    })
}
