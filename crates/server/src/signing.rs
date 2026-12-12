//! The keystore every patched APK is signed with. Created the first time a
//! build needs it; replacing it (step 7) breaks updates of installed apps.

use std::path::Path;

use serde::Serialize;
use sqlx::SqlitePool;
use ts_rs::TS;

use crate::{AppState, error::ApiResult, morphe::Signing};

const APK: &str = "apk";
const ALIAS: &str = "SuperMorph";
const KEY: &str = "keystores/apk.keystore";

#[derive(Debug, Clone, Serialize, sqlx::FromRow, TS)]
#[ts(export)]
pub struct KeystoreView {
    pub alias: String,
    /// SHA-256 of the signing certificate: what Android and Obtainium compare.
    pub certificate_sha256: String,
    pub created_at: i64,
    pub backed_up_at: Option<i64>,
}

/// The APK keystore, if one has been created.
pub async fn get(db: &SqlitePool) -> ApiResult<Option<KeystoreView>> {
    Ok(
        sqlx::query_as("SELECT alias, certificate_sha256, created_at, backed_up_at FROM keystore WHERE purpose = ?")
            .bind(APK)
            .fetch_optional(db)
            .await?,
    )
}

/// Writes the APK keystore into `dir`, creating it first if there is none.
/// Only the build worker calls this, so creation never races.
pub(crate) async fn apk_signing(state: &AppState, dir: &Path) -> anyhow::Result<Signing> {
    let keystore = dir.join("signing.keystore");
    let row: Option<(String, String, String)> =
        sqlx::query_as("SELECT file_key, alias, password FROM keystore WHERE purpose = ?")
            .bind(APK)
            .fetch_optional(&state.db)
            .await?;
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
            state.storage.put_file(KEY, &keystore).await?;
            sqlx::query(
                "INSERT INTO keystore (purpose, file_key, alias, password, certificate_sha256, created_at)
                 VALUES (?, ?, ?, ?, ?, unixepoch())",
            )
            .bind(APK)
            .bind(KEY)
            .bind(ALIAS)
            .bind(&password)
            .bind(&made.certificate_sha256)
            .execute(&state.db)
            .await?;
            tracing::info!(
                certificate = made.certificate_sha256,
                "created the APK signing keystore"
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
