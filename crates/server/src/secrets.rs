//! Encrypts the secrets kept in the database (keystore passwords, the
//! Google Play token) with a key that isn't in it: `SECRET_KEY`, else
//! `DATA_DIR/secret.key`, made on first start. A copied database alone
//! reveals nothing.

use std::path::Path;

use anyhow::{Context, bail};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use chacha20poly1305::{
    ChaCha20Poly1305, Key, Nonce,
    aead::{Aead, KeyInit},
};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;

use crate::{settings, stores::PlayAccount};

/// Marks an encrypted value; anything else is plain text from before
/// encryption, or from a backup (see [`decrypt_stored`]).
const PREFIX: &str = "enc1:";
const KEY_FILE: &str = "secret.key";

pub struct Secrets {
    cipher: ChaCha20Poly1305,
}

impl std::fmt::Debug for Secrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secrets")
    }
}

impl Secrets {
    /// From `secret_key` (any text), else the key file in `data_dir`,
    /// written with a random key if there is none.
    pub fn load(secret_key: Option<&str>, data_dir: &Path) -> anyhow::Result<Self> {
        if let Some(k) = secret_key {
            let k = k.trim();
            if k.is_empty() {
                bail!("SECRET_KEY is empty");
            }
            return Self::from_passphrase(k);
        }
        let path = data_dir.join(KEY_FILE);
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut bytes = [0u8; 32];
                rand::fill(&mut bytes);
                let t = hex::encode(bytes);
                write_private(&path, &t).with_context(|| format!("writing {}", path.display()))?;
                tracing::info!(path = %path.display(), "created the secret key; back it up with the data");
                t
            }
            Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
        };
        let text = text.trim();
        if text.is_empty() {
            bail!("{} is empty", KEY_FILE);
        }
        Ok(Self::from_key(Sha256::digest(text.as_bytes()).into()))
    }

    /// `SECRET_KEY` is chosen by a person, so it goes through Argon2 (with a
    /// fixed salt: the same text must give the same key on every start).
    fn from_passphrase(text: &str) -> anyhow::Result<Self> {
        let mut key = [0u8; 32];
        argon2::Argon2::default()
            .hash_password_into(text.as_bytes(), b"supermorph secret key", &mut key)
            .map_err(|e| anyhow::anyhow!("deriving the key from SECRET_KEY: {e}"))?;
        Ok(Self::from_key(key))
    }

    fn from_key(key: [u8; 32]) -> Self {
        Self {
            cipher: ChaCha20Poly1305::new(&Key::from(key)),
        }
    }

    pub fn encrypt(&self, plain: &str) -> String {
        let mut nonce = [0u8; 12];
        rand::fill(&mut nonce);
        let sealed = self
            .cipher
            .encrypt(&Nonce::from(nonce), plain.as_bytes())
            .expect("encrypting in memory can't fail");
        let mut out = nonce.to_vec();
        out.extend(sealed);
        format!("{PREFIX}{}", B64.encode(out))
    }

    /// Decrypts `stored`; plain text is returned as it is.
    pub fn decrypt(&self, stored: &str) -> anyhow::Result<String> {
        let Some(b64) = stored.strip_prefix(PREFIX) else {
            return Ok(stored.to_string());
        };
        let raw = B64.decode(b64).context("a stored secret is damaged")?;
        if raw.len() < 12 {
            bail!("a stored secret is damaged");
        }
        let (nonce, sealed) = raw.split_at(12);
        let nonce: [u8; 12] = nonce.try_into().expect("12 bytes");
        let plain = self.cipher.decrypt(&Nonce::from(nonce), sealed).map_err(|_| {
            anyhow::anyhow!(
                "can't decrypt a stored secret: SECRET_KEY (or DATA_DIR/{KEY_FILE}) isn't the one it was saved with"
            )
        })?;
        String::from_utf8(plain).context("a stored secret is damaged")
    }
}

#[cfg(unix)]
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?
        .write_all(text.as_bytes())
}

#[cfg(not(unix))]
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    std::fs::write(path, text)
}

/// Encrypts secrets still stored in plain text: saved before secrets were
/// encrypted, or restored from a backup.
pub async fn encrypt_stored(db: &SqlitePool, secrets: &Secrets) -> anyhow::Result<()> {
    let rows: Vec<(i64, String, Option<String>)> = sqlx::query_as("SELECT id, password, key_password FROM keystore")
        .fetch_all(db)
        .await?;
    let seal = |s: &str| {
        if s.starts_with(PREFIX) {
            s.to_string()
        } else {
            secrets.encrypt(s)
        }
    };
    for (id, password, key_password) in rows {
        sqlx::query("UPDATE keystore SET password = ?, key_password = ? WHERE id = ?")
            .bind(seal(&password))
            .bind(key_password.as_deref().map(seal))
            .bind(id)
            .execute(db)
            .await?;
    }
    if let Some(mut play) = settings::read::<PlayAccount>(db, settings::PLAY).await?
        && !play.aas_token.starts_with(PREFIX)
    {
        play.aas_token = secrets.encrypt(&play.aas_token);
        settings::write(db, settings::PLAY, Some(&play)).await?;
    }
    Ok(())
}

/// Decrypts every stored secret in `db` (a copy going into a backup, which
/// is itself encrypted with a passphrase), so the backup can be restored on
/// a server with another key.
pub async fn decrypt_stored(db: &SqlitePool, secrets: &Secrets) -> anyhow::Result<()> {
    let rows: Vec<(i64, String, Option<String>)> = sqlx::query_as("SELECT id, password, key_password FROM keystore")
        .fetch_all(db)
        .await?;
    for (id, password, key_password) in rows {
        sqlx::query("UPDATE keystore SET password = ?, key_password = ? WHERE id = ?")
            .bind(secrets.decrypt(&password)?)
            .bind(key_password.map(|k| secrets.decrypt(&k)).transpose()?)
            .bind(id)
            .execute(db)
            .await?;
    }
    if let Some(mut play) = settings::read::<PlayAccount>(db, settings::PLAY).await? {
        play.aas_token = secrets.decrypt(&play.aas_token)?;
        settings::write(db, settings::PLAY, Some(&play)).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_rejects_another_key() {
        let s = Secrets::from_passphrase("one").unwrap();
        let sealed = s.encrypt("hunter2");
        assert!(sealed.starts_with(PREFIX));
        assert_ne!(s.encrypt("hunter2"), sealed, "a fresh nonce each time");
        assert_eq!(s.decrypt(&sealed).unwrap(), "hunter2");
        assert_eq!(s.decrypt("plain").unwrap(), "plain");
        let err = Secrets::from_passphrase("two").unwrap().decrypt(&sealed).unwrap_err();
        assert!(err.to_string().contains("SECRET_KEY"), "{err}");
    }

    #[test]
    fn makes_a_key_file_once() {
        let dir = tempfile::tempdir().unwrap();
        let a = Secrets::load(None, dir.path()).unwrap();
        let sealed = a.encrypt("x");
        let b = Secrets::load(None, dir.path()).unwrap();
        assert_eq!(b.decrypt(&sealed).unwrap(), "x");
        let c = Secrets::load(Some("env key"), dir.path()).unwrap();
        assert!(c.decrypt(&sealed).is_err());
    }
}
