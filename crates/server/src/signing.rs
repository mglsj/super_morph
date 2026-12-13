//! Signing keys, each created the first time it is needed: one for every
//! patched APK (replacing it, step 7, breaks updates of installed apps) and
//! one for the F-Droid repo index (its fingerprint is how phones trust the
//! repo).

use std::path::Path;

use serde::Serialize;
use sqlx::SqlitePool;
use ts_rs::TS;

use crate::{AppState, error::ApiResult, morphe::Signing};

const ALIAS: &str = "SuperMorph";

/// What a key signs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
        format!("keystores/{}.keystore", self.as_str())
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
        sqlx::query_as::<_, (String, String, String)>(
            "SELECT file_key, alias, password FROM keystore WHERE purpose = ?",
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
    let (alias, password) = match row {
        Some((key, alias, password)) => {
            state.storage.get_to_file(&key, &keystore).await?;
            (alias, password)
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
            .bind(&password)
            .bind(&made.certificate_sha256)
            .execute(&state.db)
            .await?;
            tracing::info!(
                purpose = purpose.as_str(),
                certificate = made.certificate_sha256,
                "created a signing keystore"
            );
            (ALIAS.to_string(), password)
        }
    };
    Ok(Signing {
        keystore,
        alias,
        password,
    })
}

fn random_password() -> String {
    let mut bytes = [0u8; 24];
    rand::fill(&mut bytes);
    hex::encode(bytes)
}
