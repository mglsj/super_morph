//! Files uploaded for file, image and folder options. A profile's option
//! value refers to one with a marker (see [`crate::selection::rules::file_marker`]).

use std::collections::HashMap;

use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::{Sqlite, SqlitePool, Transaction};
use ts_rs::TS;

use crate::{
    AppState,
    error::{ApiError, ApiResult},
    profiles,
    selection::rules::file_marker,
};

type Result<T> = ApiResult<T>;

/// Largest file accepted for a file or image option.
pub const MAX_BYTES: usize = 50 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct OptionFileView {
    pub id: i64,
    pub original_name: String,
    pub size: i64,
    /// Value to put in the option.
    pub marker: String,
}

impl OptionFileView {
    fn new(id: i64, original_name: String, size: i64) -> Self {
        Self {
            id,
            original_name,
            size,
            marker: file_marker(id),
        }
    }
}

pub async fn list(db: &SqlitePool, profile_id: i64) -> Result<Vec<OptionFileView>> {
    let rows: Vec<(i64, String, i64)> =
        sqlx::query_as("SELECT id, original_name, size FROM option_file WHERE profile_id = ? ORDER BY id")
            .bind(profile_id)
            .fetch_all(db)
            .await?;
    Ok(rows
        .into_iter()
        .map(|(id, name, size)| OptionFileView::new(id, name, size))
        .collect())
}

pub async fn add(state: &AppState, profile_id: i64, name: &str, bytes: &[u8]) -> Result<OptionFileView> {
    profiles::get(&state.db, profile_id).await?;
    if bytes.is_empty() {
        return Err(ApiError::BadRequest("the file is empty".into()));
    }
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name).trim();
    let name = if name.is_empty() { "file" } else { name };
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "-_.".contains(c) {
                c
            } else {
                '_'
            }
        })
        .take(80)
        .collect();
    let mut nonce = [0u8; 8];
    rand::fill(&mut nonce);
    let key = format!("option-files/{profile_id}/{}-{safe}", hex::encode(nonce));

    // The row is only committed once the file is stored.
    let mut tx = state.db.begin().await?;
    let res = sqlx::query(
        "INSERT INTO option_file (profile_id, file_key, original_name, sha256, size, created_at)
         VALUES (?, ?, ?, ?, ?, unixepoch())",
    )
    .bind(profile_id)
    .bind(&key)
    .bind(name)
    .bind(hex::encode(Sha256::digest(bytes)))
    .bind(bytes.len() as i64)
    .execute(&mut *tx)
    .await?;
    state.storage.put_bytes(&key, bytes.to_vec()).await?;
    tx.commit().await?;
    Ok(OptionFileView::new(
        res.last_insert_rowid(),
        name.to_string(),
        bytes.len() as i64,
    ))
}

/// Deletes an uploaded file. Saved option values that use it are forgotten,
/// so those options go back to their defaults.
pub async fn delete(state: &AppState, id: i64) -> Result<()> {
    let row: Option<(i64, String)> = sqlx::query_as("SELECT profile_id, file_key FROM option_file WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    let (profile_id, key) = row.ok_or(ApiError::NotFound)?;
    let mut tx = state.db.begin().await?;
    // json_each yields a scalar value itself, or each item of a list.
    sqlx::query(
        "DELETE FROM option_value WHERE profile_id = ?
         AND EXISTS (SELECT 1 FROM json_each(option_value.value) WHERE json_each.value = ?)",
    )
    .bind(profile_id)
    .bind(file_marker(id))
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM option_file WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    delete_unreferenced(state, [key]).await;
    Ok(())
}

/// Gives profile `to` its own rows for `from`'s files (sharing the stored
/// objects). Returns old id -> new id.
pub(crate) async fn copy_to(tx: &mut Transaction<'_, Sqlite>, from: i64, to: i64) -> Result<HashMap<i64, i64>> {
    let files: Vec<(i64, String, String, String, i64)> = sqlx::query_as(
        "SELECT id, file_key, original_name, sha256, size FROM option_file WHERE profile_id = ? ORDER BY id",
    )
    .bind(from)
    .fetch_all(&mut **tx)
    .await?;
    let mut remap = HashMap::new();
    for (old, key, name, sha, size) in files {
        let res = sqlx::query(
            "INSERT INTO option_file (profile_id, file_key, original_name, sha256, size, created_at)
             VALUES (?, ?, ?, ?, ?, unixepoch())",
        )
        .bind(to)
        .bind(key)
        .bind(name)
        .bind(sha)
        .bind(size)
        .execute(&mut **tx)
        .await?;
        remap.insert(old, res.last_insert_rowid());
    }
    Ok(remap)
}

/// Deletes stored objects that no option_file row points at any more.
pub(crate) async fn delete_unreferenced(state: &AppState, keys: impl IntoIterator<Item = String>) {
    for key in keys {
        let still_used: std::result::Result<Option<i64>, _> =
            sqlx::query_scalar("SELECT id FROM option_file WHERE file_key = ? LIMIT 1")
                .bind(&key)
                .fetch_optional(&state.db)
                .await;
        if matches!(still_used, Ok(None))
            && let Err(e) = state.storage.delete(&key).await
        {
            tracing::warn!(error = ?e, key, "could not delete option file");
        }
    }
}
