//! Admin account and session logic. There is exactly one admin.

use std::sync::OnceLock;

use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;

pub const SESSION_COOKIE: &str = "sm_session";
pub const SESSION_TTL_SECS: i64 = 30 * 24 * 60 * 60;
pub const MIN_PASSWORD_LEN: usize = 8;
pub const MAX_USERNAME_LEN: usize = 64;
/// The single admin's row id (the schema allows no other).
pub const ADMIN_ID: i64 = 1;
const DEFAULT_ADMIN_USERNAME: &str = "admin";

#[derive(Debug, thiserror::Error)]
pub enum CredentialError {
    #[error("username must be 1-{MAX_USERNAME_LEN} characters")]
    Username,
    #[error("password must be at least {MIN_PASSWORD_LEN} characters")]
    Password,
}

/// Trims the username and checks both fields. Returns the trimmed username.
pub fn validate_credentials(username: &str, password: &str) -> Result<String, CredentialError> {
    let username = username.trim();
    if username.is_empty() || username.chars().count() > MAX_USERNAME_LEN {
        return Err(CredentialError::Username);
    }
    if password.chars().count() < MIN_PASSWORD_LEN {
        return Err(CredentialError::Password);
    }
    Ok(username.to_string())
}

fn now() -> i64 {
    time::OffsetDateTime::now_utc().unix_timestamp()
}

async fn hash_password(password: &str) -> anyhow::Result<String> {
    let password = password.to_owned();
    tokio::task::spawn_blocking(move || {
        Argon2::default()
            .hash_password(password.as_bytes())
            .map(|h| h.to_string())
            .map_err(|e| anyhow::anyhow!("hashing password: {e}"))
    })
    .await?
}

async fn verify_password(password: &str, hash: &str) -> anyhow::Result<bool> {
    let (password, hash) = (password.to_owned(), hash.to_owned());
    tokio::task::spawn_blocking(move || {
        let parsed = PasswordHash::new(&hash).map_err(|e| anyhow::anyhow!("bad stored hash: {e}"))?;
        Ok(Argon2::default().verify_password(password.as_bytes(), &parsed).is_ok())
    })
    .await?
}

/// A hash to verify against when the username is wrong, so a failed login
/// takes the same time whether or not the username exists.
fn dummy_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| {
        Argon2::default()
            .hash_password(b"supermorph-dummy-password")
            .expect("hashing dummy password")
            .to_string()
    })
}

pub async fn admin_exists(db: &SqlitePool) -> sqlx::Result<bool> {
    let row: Option<(i64,)> = sqlx::query_as("SELECT id FROM admin WHERE id = ?")
        .bind(ADMIN_ID)
        .fetch_optional(db)
        .await?;
    Ok(row.is_some())
}

/// Writes the admin row. With `overwrite` false an existing admin is left
/// alone. Returns whether a row was written.
async fn write_admin<'e>(
    db: impl sqlx::SqliteExecutor<'e>,
    username: &str,
    password_hash: &str,
    overwrite: bool,
) -> sqlx::Result<bool> {
    let sql = if overwrite {
        "INSERT INTO admin (id, username, password_hash, created_at, updated_at) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET username = excluded.username,
             password_hash = excluded.password_hash, updated_at = excluded.updated_at"
    } else {
        "INSERT INTO admin (id, username, password_hash, created_at, updated_at) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT(id) DO NOTHING"
    };
    let now_ts = now();
    let res = sqlx::query(sql)
        .bind(ADMIN_ID)
        .bind(username)
        .bind(password_hash)
        .bind(now_ts)
        .bind(now_ts)
        .execute(db)
        .await?;
    Ok(res.rows_affected() == 1)
}

/// Creates the admin if none exists. Returns `false` when one already
/// exists (nothing is changed). Credentials must already be validated.
/// Hold `AppState::setup_lock` around it while a backup could be restored.
pub async fn create_admin(db: &SqlitePool, username: &str, password: &str) -> anyhow::Result<bool> {
    let hash = hash_password(password).await?;
    Ok(write_admin(db, username, &hash, false).await?)
}

/// Applies `ADMIN_USERNAME`/`ADMIN_PASSWORD` only when there is no admin
/// yet; otherwise they are ignored without being validated. The username
/// defaults to `admin`.
pub async fn bootstrap_admin(db: &SqlitePool, username: Option<&str>, password: &str) -> anyhow::Result<bool> {
    if admin_exists(db).await? {
        return Ok(false);
    }
    let username = validate_credentials(username.unwrap_or(DEFAULT_ADMIN_USERNAME), password)?;
    create_admin(db, &username, password).await
}

/// Sets the admin's password, and its username when one is given (else the
/// current name is kept), creating the admin if needed. Ends every session.
/// For lockout recovery from the CLI.
pub async fn reset_admin(db: &SqlitePool, username: Option<&str>, password: &str) -> anyhow::Result<()> {
    let current: Option<(String,)> = sqlx::query_as("SELECT username FROM admin WHERE id = ?")
        .bind(ADMIN_ID)
        .fetch_optional(db)
        .await?;
    let username = username
        .map(str::to_owned)
        .or(current.map(|(name,)| name))
        .unwrap_or_else(|| DEFAULT_ADMIN_USERNAME.to_owned());
    let username = validate_credentials(&username, password)?;
    let hash = hash_password(password).await?;
    let mut tx = db.begin().await?;
    write_admin(&mut *tx, &username, &hash, true).await?;
    sqlx::query("DELETE FROM session").execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct Admin {
    pub id: i64,
    pub username: String,
}

/// Checks credentials. Returns the stored admin on success.
pub async fn check_login(db: &SqlitePool, username: &str, password: &str) -> anyhow::Result<Option<Admin>> {
    let row: Option<(i64, String, String)> =
        sqlx::query_as("SELECT id, username, password_hash FROM admin WHERE id = ?")
            .bind(ADMIN_ID)
            .fetch_optional(db)
            .await?;
    match row {
        Some((id, name, hash)) if name == username.trim() => Ok(verify_password(password, &hash)
            .await?
            .then_some(Admin { id, username: name })),
        _ => {
            verify_password(password, dummy_hash()).await?;
            Ok(None)
        }
    }
}

fn token_hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// Starts an admin session and returns the raw token for the cookie. Only
/// its hash is stored.
pub async fn create_session(db: &SqlitePool) -> anyhow::Result<String> {
    let mut bytes = [0u8; 32];
    rand::fill(&mut bytes);
    let token = hex::encode(bytes);
    let now_ts = now();
    sqlx::query("DELETE FROM session WHERE expires_at <= ?")
        .bind(now_ts)
        .execute(db)
        .await?;
    sqlx::query("INSERT INTO session (token_hash, admin_id, created_at, expires_at) VALUES (?, ?, ?, ?)")
        .bind(token_hash(&token))
        .bind(ADMIN_ID)
        .bind(now_ts)
        .bind(now_ts + SESSION_TTL_SECS)
        .execute(db)
        .await?;
    Ok(token)
}

/// Looks up the admin for a live session token.
pub async fn session_admin(db: &SqlitePool, token: &str) -> sqlx::Result<Option<Admin>> {
    let row: Option<(i64, String)> = sqlx::query_as(
        "SELECT a.id, a.username FROM session s JOIN admin a ON a.id = s.admin_id
         WHERE s.token_hash = ? AND s.expires_at > ?",
    )
    .bind(token_hash(token))
    .bind(now())
    .fetch_optional(db)
    .await?;
    Ok(row.map(|(id, username)| Admin { id, username }))
}

pub async fn delete_session(db: &SqlitePool, token: &str) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM session WHERE token_hash = ?")
        .bind(token_hash(token))
        .execute(db)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_credentials() {
        assert_eq!(validate_credentials("  bob ", "12345678").unwrap(), "bob");
        assert!(matches!(
            validate_credentials("", "12345678"),
            Err(CredentialError::Username)
        ));
        assert!(matches!(
            validate_credentials(&"x".repeat(65), "12345678"),
            Err(CredentialError::Username)
        ));
        assert!(matches!(
            validate_credentials("bob", "1234567"),
            Err(CredentialError::Password)
        ));
    }

    #[test]
    fn token_hash_is_stable_and_not_the_token() {
        assert_eq!(token_hash("abc"), token_hash("abc"));
        assert_ne!(token_hash("abc"), "abc");
    }
}
