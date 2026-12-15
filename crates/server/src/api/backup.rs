//! Backups: made by the admin, restored from the setup page.

use axum::{
    Json,
    body::Body,
    extract::{Multipart, State, multipart::MultipartError},
    response::Response,
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use ts_rs::TS;

use super::{AdminSession, attachment, private};
use crate::{
    AppState, backup,
    error::{ApiError, ApiResult},
};

#[derive(Deserialize, TS)]
#[ts(export)]
pub struct BackupRequest {
    pub passphrase: String,
}

/// The backup zip, encrypted with the passphrase.
pub async fn export(
    _: AdminSession,
    State(state): State<AppState>,
    Json(body): Json<BackupRequest>,
) -> ApiResult<Response> {
    let (file, size) = backup::export(&state, &body.passphrase).await?;
    let date = time::OffsetDateTime::now_utc().date();
    let stream = tokio_util::io::ReaderStream::new(tokio::fs::File::from_std(file));
    Ok(private(attachment(
        "application/zip",
        &format!("supermorph-backup-{date}.zip"),
        Some(size),
        Body::from_stream(stream),
    )?))
}

/// Restores a backup before setup: form fields `file` and `passphrase`.
/// Sign in with the backup's admin afterwards.
pub async fn restore(State(state): State<AppState>, mut multipart: Multipart) -> ApiResult<Json<Value>> {
    let bad = |e: MultipartError| ApiError::BadRequest(e.body_text());
    let upload = tempfile::NamedTempFile::new_in(state.config.tmp_dir()).map_err(anyhow::Error::from)?;
    let mut got_file = false;
    let mut passphrase = String::new();
    while let Some(mut field) = multipart.next_field().await.map_err(bad)? {
        match field.name() {
            Some("file") => {
                let mut out = tokio::fs::File::create(upload.path())
                    .await
                    .map_err(anyhow::Error::from)?;
                let mut remaining = backup::MAX_BACKUP_BYTES;
                while let Some(chunk) = field.chunk().await.map_err(bad)? {
                    remaining = remaining
                        .checked_sub(chunk.len())
                        .ok_or_else(|| ApiError::BadRequest("backup exceeds 2 GiB".into()))?;
                    out.write_all(&chunk).await.map_err(anyhow::Error::from)?;
                }
                out.flush().await.map_err(anyhow::Error::from)?;
                got_file = true;
            }
            Some("passphrase") => passphrase = field.text().await.map_err(bad)?,
            _ => {}
        }
    }
    if !got_file {
        return Err(ApiError::BadRequest("choose the backup file".into()));
    }
    backup::restore(&state, upload.path(), &passphrase).await?;
    Ok(Json(json!({ "ok": true })))
}
