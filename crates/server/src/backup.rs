//! Backups: the database plus the files it can't do without (keystores,
//! option uploads, patch bundles), in a zip encrypted with a passphrase
//! (AES-256). APKs, builds' files and logs are left out: they are large and
//! can be made again. Secrets are stored decrypted inside (the passphrase
//! protects them), so a backup restores on a server with another
//! `SECRET_KEY`. Restored from the setup page, before an admin exists.

use std::{
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
    str::FromStr,
};

use anyhow::Context;
use serde::{Deserialize, Serialize};
use sqlx::{
    AssertSqlSafe, Connection, SqlitePool,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};
use zip::{AesMode, CompressionMethod, ZipArchive, ZipWriter, result::ZipError, write::SimpleFileOptions};

use crate::{
    AppState, auth,
    builds::BuildStatus,
    error::{ApiError, ApiResult},
    repo, secrets,
};

const MANIFEST: &str = "supermorph-backup.json";
const DB_ENTRY: &str = "supermorph.db";
const FILES: &str = "files/";
const FORMAT: u32 = 1;
/// Largest backup accepted for restoring.
pub const MAX_BACKUP_BYTES: usize = 2 << 30;

#[derive(Debug, Serialize, Deserialize)]
struct Manifest {
    format: u32,
    created_at: i64,
    server_version: String,
}

/// Most a backup may unpack to: they hold no APKs, so this is plenty, and
/// it stops a small zip from filling the disk before setup.
const MAX_UNPACKED_BYTES: u64 = 4 << 30;

/// The stored files a database refers to: what a backup carries.
const FILE_KEYS: &str =
    "SELECT file_key FROM keystore UNION SELECT file_key FROM option_file UNION SELECT file_key FROM bundle";

fn check_passphrase(p: &str) -> ApiResult<()> {
    if p.chars().count() < 8 {
        return Err(ApiError::BadRequest(
            "the passphrase needs at least 8 characters".into(),
        ));
    }
    Ok(())
}

async fn open(path: &Path) -> anyhow::Result<SqlitePool> {
    let options = SqliteConnectOptions::from_str("sqlite:")?
        .filename(path)
        .foreign_keys(false);
    Ok(SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await?)
}

/// Makes a backup, encrypted with `passphrase`: an unnamed temporary file
/// (gone when closed) and its size. Marks the keystores in it backed up.
pub async fn export(state: &AppState, passphrase: &str) -> ApiResult<(std::fs::File, u64)> {
    check_passphrase(passphrase)?;
    let dir = tempfile::tempdir_in(state.config.tmp_dir()).context("making a temporary directory")?;
    let db_path = dir.path().join(DB_ENTRY);
    sqlx::query("VACUUM INTO ?")
        .bind(db_path.to_string_lossy().into_owned())
        .execute(&state.db)
        .await?;
    let copy = open(&db_path).await?;
    sqlx::query("DELETE FROM session").execute(&copy).await?;
    sqlx::query("DELETE FROM agent_credentials").execute(&copy).await?;
    sqlx::query("UPDATE agent_config SET enabled=0").execute(&copy).await?;
    secrets::decrypt_stored(&copy, &state.secrets).await?;
    let keys: Vec<String> = sqlx::query_scalar(FILE_KEYS).fetch_all(&copy).await?;
    let mut files = Vec::new();
    for (i, key) in keys.into_iter().enumerate() {
        let path = dir.path().join(format!("file{i}"));
        state
            .storage
            .get_to_file(&key, &path)
            .await
            .with_context(|| format!("cannot back up required file {key}"))?;
        files.push((key, path));
    }
    let included = serde_json::to_string(&files.iter().map(|(k, _)| k).collect::<Vec<_>>()).context("listing files")?;
    // The keystores in it are backed up, here and on a server it restores to.
    const MARK: &str =
        "UPDATE keystore SET backed_up_at = unixepoch() WHERE file_key IN (SELECT value FROM json_each(?))";
    sqlx::query(MARK).bind(&included).execute(&copy).await?;
    copy.close().await;
    let mut unpacked = tokio::fs::metadata(&db_path)
        .await
        .context("checking database size")?
        .len();
    for (_, path) in &files {
        unpacked = unpacked.saturating_add(tokio::fs::metadata(path).await.context("checking file size")?.len());
    }
    check_sizes(unpacked, 0)?;
    let manifest = Manifest {
        format: FORMAT,
        created_at: time::OffsetDateTime::now_utc().unix_timestamp(),
        server_version: env!("CARGO_PKG_VERSION").into(),
    };
    let out = tempfile::tempfile_in(state.config.tmp_dir()).context("making the backup file")?;
    let passphrase = passphrase.to_string();
    let backup = tokio::task::spawn_blocking(move || write_zip(out, &manifest, &db_path, &files, &passphrase))
        .await
        .context("writing the backup")??;
    check_sizes(unpacked, backup.1)?;
    sqlx::query(MARK).bind(&included).execute(&state.db).await?;
    Ok(backup)
}

fn check_sizes(unpacked: u64, compressed: u64) -> ApiResult<()> {
    if unpacked > MAX_UNPACKED_BYTES || compressed > MAX_BACKUP_BYTES as u64 {
        return Err(ApiError::BadRequest(
            "backup exceeds the restore limit (2 GiB compressed, 4 GiB unpacked)".into(),
        ));
    }
    Ok(())
}

fn write_zip(
    out: std::fs::File,
    manifest: &Manifest,
    db: &Path,
    files: &[(String, PathBuf)],
    passphrase: &str,
) -> anyhow::Result<(std::fs::File, u64)> {
    let mut zip = ZipWriter::new(out);
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .large_file(true)
        .with_aes_encryption(AesMode::Aes256, passphrase);
    zip.start_file(MANIFEST, options)?;
    zip.write_all(&serde_json::to_vec_pretty(manifest)?)?;
    zip.start_file(DB_ENTRY, options)?;
    std::io::copy(&mut std::fs::File::open(db)?, &mut zip)?;
    for (key, path) in files {
        zip.start_file(format!("{FILES}{key}"), options)?;
        std::io::copy(&mut std::fs::File::open(path)?, &mut zip)?;
    }
    let mut out = zip.finish()?;
    let size = out.seek(std::io::SeekFrom::End(0))?;
    out.rewind()?;
    Ok((out, size))
}

/// What the zip held, unpacked into a directory.
struct Unpacked {
    db: PathBuf,
    files: Vec<(String, PathBuf)>,
}

fn unpack(zip: &Path, passphrase: &str, dir: &Path) -> ApiResult<Unpacked> {
    let not_backup = || ApiError::BadRequest("this is not a SuperMorph backup".into());
    let file = std::fs::File::open(zip).context("opening the backup")?;
    let mut archive = ZipArchive::new(file).map_err(|_| not_backup())?;
    let manifest: Manifest = {
        let mut entry = archive
            .by_name_decrypt(MANIFEST, passphrase.as_bytes())
            .map_err(|e| match e {
                ZipError::InvalidPassword => ApiError::BadRequest("wrong passphrase".into()),
                _ => not_backup(),
            })?;
        let mut text = String::new();
        entry.read_to_string(&mut text).map_err(|_| not_backup())?;
        serde_json::from_str(&text).map_err(|_| not_backup())?
    };
    if manifest.format != FORMAT {
        return Err(ApiError::BadRequest(format!(
            "the backup's format ({}) is not one this server reads",
            manifest.format
        )));
    }
    let mut budget = MAX_UNPACKED_BYTES;
    let db = dir.join(DB_ENTRY);
    extract(&mut archive, DB_ENTRY, passphrase, &db, &mut budget)?;
    let names: Vec<String> = archive
        .file_names()
        .filter_map(|n| n.ok().map(|n| n.into_owned()))
        .filter(|n| n.starts_with(FILES))
        .collect();
    let mut files = Vec::new();
    for (i, name) in names.into_iter().enumerate() {
        let key = &name[FILES.len()..];
        if key.is_empty() || key.split('/').any(|p| p.is_empty() || p == "." || p == "..") {
            return Err(not_backup());
        }
        let path = dir.join(format!("file{i}"));
        extract(&mut archive, &name, passphrase, &path, &mut budget)?;
        files.push((key.to_string(), path));
    }
    Ok(Unpacked { db, files })
}

/// Unpacks one entry, taking its size from `budget`.
fn extract<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    name: &str,
    passphrase: &str,
    dest: &Path,
    budget: &mut u64,
) -> ApiResult<()> {
    let entry = archive
        .by_name_decrypt(name, passphrase.as_bytes())
        .map_err(|e| ApiError::BadRequest(format!("the backup is damaged ({name}: {e})")))?;
    let mut out = std::fs::File::create(dest).context("unpacking the backup")?;
    let copied = std::io::copy(&mut entry.take(*budget + 1), &mut out)
        .map_err(|e| ApiError::BadRequest(format!("the backup is damaged ({name}: {e})")))?;
    if copied > *budget {
        return Err(ApiError::BadRequest("the backup unpacks to too much data".into()));
    }
    *budget -= copied;
    Ok(())
}

/// Replaces everything with the backup in the zip at `zip`. Only before
/// setup: the backup brings its own admin.
pub async fn restore(state: &AppState, zip: &Path, passphrase: &str) -> ApiResult<()> {
    let _setup = state.setup_lock.lock().await;
    if auth::admin_exists(&state.db).await? {
        return Err(ApiError::Conflict("a backup can only be restored before setup"));
    }
    let dir = tempfile::tempdir_in(state.config.tmp_dir()).context("making a temporary directory")?;
    let (zip, passphrase, path) = (zip.to_path_buf(), passphrase.to_string(), dir.path().to_path_buf());
    let mut unpacked = tokio::task::spawn_blocking(move || unpack(&zip, &passphrase, &path))
        .await
        .context("reading the backup")??;

    // Bring the copy up to this server's schema, and seal its secrets with this server's key.
    let copy = open(&unpacked.db).await?;
    sqlx::migrate!("./migrations").run(&copy).await.map_err(|e| {
        ApiError::BadRequest(format!(
            "the backup's database can't be used (made by a newer SuperMorph?): {e}"
        ))
    })?;
    if !auth::admin_exists(&copy).await? {
        return Err(ApiError::BadRequest("the backup has no admin account".into()));
    }
    secrets::encrypt_stored(&copy, &state.secrets).await?;
    // Only the files its database refers to: a backup can't write anywhere else in storage.
    let mut wanted: std::collections::HashSet<String> = sqlx::query_scalar(FILE_KEYS)
        .fetch_all(&copy)
        .await?
        .into_iter()
        .collect();
    for (key, _) in &unpacked.files {
        if !wanted.remove(key) {
            return Err(ApiError::BadRequest(format!(
                "the backup holds an unexpected file ({key})"
            )));
        }
    }
    if !wanted.is_empty() {
        return Err(ApiError::BadRequest("the backup is missing required files".into()));
    }

    let _repo = repo::changing_key(state).await;
    // Public downloads can create a repository key before setup. Stage
    // its replacement separately so rollback leaves the live key intact.
    let existing: Option<String> = sqlx::query_scalar("SELECT file_key FROM keystore WHERE purpose = 'fdroid'")
        .fetch_optional(&state.db)
        .await?;
    if let Some(old) = existing
        && let Some((key, _)) = unpacked.files.iter_mut().find(|(key, _)| *key == old)
    {
        let staged = format!("keystores/fdroid-{:032x}.keystore", rand::random::<u128>());
        let changed = sqlx::query("UPDATE keystore SET file_key = ? WHERE file_key = ? AND purpose = 'fdroid'")
            .bind(&staged)
            .bind(&old)
            .execute(&copy)
            .await?;
        if changed.rows_affected() != 1 {
            return Err(ApiError::BadRequest("unexpected repository key in backup".into()));
        }
        *key = staged;
    }
    copy.close().await;
    let mut stored = Vec::new();
    let mut result = Ok(());
    for (key, path) in &unpacked.files {
        if let Err(e) = state.storage.put_file(key, path).await {
            result = Err(e);
            break;
        }
        stored.push(key);
    }
    if result.is_ok() {
        result = copy_tables(&state.db, &unpacked.db).await;
    }
    if let Err(e) = result {
        // Leave storage as it was: the database still refers to none of these.
        for key in stored {
            if let Err(e) = state.storage.delete(key).await {
                tracing::warn!(error = ?e, key, "could not remove a file of a failed restore");
            }
        }
        return Err(e.into());
    }
    state.bundle_cache.lock().unwrap().clear();
    state.builds.wake.notify_one();
    tracing::info!(files = unpacked.files.len(), "restored a backup");
    Ok(())
}

/// Replaces every table's rows (but sessions and migrations) with the backup's.
async fn copy_tables(db: &SqlitePool, backup: &Path) -> anyhow::Result<()> {
    let mut conn = db.acquire().await?;
    // Never return a connection with an attached backup to the pool, even on cancellation.
    conn.close_on_drop();
    sqlx::query("ATTACH DATABASE ? AS backup")
        .bind(backup.to_string_lossy().into_owned())
        .execute(&mut *conn)
        .await?;
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM main.sqlite_master WHERE type = 'table'
               AND name NOT LIKE 'sqlite_%' AND name NOT IN ('_sqlx_migrations', 'session')",
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut tx = conn.begin().await?;
    sqlx::query("PRAGMA defer_foreign_keys = ON").execute(&mut *tx).await?;
    for t in &tables {
        // Table names from sqlite_master, not from the backup's user.
        sqlx::query(AssertSqlSafe(format!("DELETE FROM main.\"{t}\"")))
            .execute(&mut *tx)
            .await?;
        sqlx::query(AssertSqlSafe(format!(
            "INSERT INTO main.\"{t}\" SELECT * FROM backup.\"{t}\""
        )))
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("DELETE FROM agent_credentials").execute(&mut *tx).await?;
    sqlx::query("UPDATE agent_config SET enabled=0")
        .execute(&mut *tx)
        .await?;
    tidy_after_restore(&mut tx).await?;
    tx.commit().await?;
    Ok(())
}

/// Forgets what the backup didn't bring: APKs and build files, tool jars
/// of another machine. Build records stay (their version codes keep new
/// builds updates on phones); the next check rebuilds what is enabled.
async fn tidy_after_restore(db: &mut sqlx::SqliteConnection) -> anyhow::Result<()> {
    // These builds never ran here: drop the failure notices the build_result
    // trigger raises for them.
    let last_notice: i64 = sqlx::query_scalar("SELECT coalesce(max(id), 0) FROM notifications")
        .fetch_one(&mut *db)
        .await?;
    sqlx::query(
        "UPDATE build SET status = ?, error = 'not finished when the backup was made', finished_at = unixepoch()
         WHERE status IN (?, ?)",
    )
    .bind(BuildStatus::Failed)
    .bind(BuildStatus::Queued)
    .bind(BuildStatus::Running)
    .execute(&mut *db)
    .await?;
    sqlx::query("DELETE FROM notifications WHERE id > ?")
        .bind(last_notice)
        .execute(&mut *db)
        .await?;
    sqlx::query(
        "UPDATE build SET apk_file_id = NULL, artifact_key = NULL, log_key = NULL, icon_key = NULL, fingerprint = NULL",
    )
    .execute(&mut *db)
    .await?;
    sqlx::query("DELETE FROM apk_file").execute(&mut *db).await?;
    let tools: Vec<(i64, String)> = sqlx::query_as("SELECT id, path FROM tool_version")
        .fetch_all(&mut *db)
        .await?;
    for (id, path) in tools {
        if !Path::new(&path).is_file() {
            sqlx::query("DELETE FROM tool_version WHERE id = ?")
                .bind(id)
                .execute(&mut *db)
                .await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn export_respects_both_restore_limits() {
        let limit = MAX_BACKUP_BYTES as u64;
        assert!(check_sizes(MAX_UNPACKED_BYTES, limit).is_ok());
        assert!(check_sizes(MAX_UNPACKED_BYTES + 1, 1).is_err());
        assert!(check_sizes(MAX_UNPACKED_BYTES, limit + 1).is_err());
    }
}
