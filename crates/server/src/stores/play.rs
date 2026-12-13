//! Google Play through `gpapi` (EFF's client). Play only serves the
//! latest version of an app. Split APKs are packed into an .apks bundle.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context, anyhow, bail};
use gpapi::Gpapi;
use tokio::sync::Mutex;

use super::{PlayAccount, RemoteVersion, fetch_to};

/// Runs a gpapi call. Its futures aren't `Send` (they hold `Box<dyn
/// Error>` across awaits), so each runs on a blocking thread with its own
/// single-threaded runtime.
async fn isolated<T, F, Fut>(f: F) -> anyhow::Result<T>
where
    T: Send + 'static,
    F: FnOnce() -> Fut + Send + 'static,
    Fut: std::future::Future<Output = anyhow::Result<T>>,
{
    tokio::task::spawn_blocking(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(f())
    })
    .await?
}

/// Signs in with the one-time OAuth token and checks the account works.
pub(super) async fn sign_in(email: &str, oauth_token: &str, device: &str) -> anyhow::Result<PlayAccount> {
    let (email, oauth_token, device) = (email.to_string(), oauth_token.to_string(), device.to_string());
    isolated(move || async move {
        let mut api = Gpapi::new(device.as_str(), email.as_str());
        api.request_aas_token(oauth_token)
            .await
            .map_err(|e| anyhow!("Google rejected the token ({e}); a token works only once, so get a fresh one"))?;
        let aas_token = api.get_aas_token().context("Google returned no token")?.to_string();
        api.login()
            .await
            .map_err(|e| anyhow!("signing in to Google Play failed: {e}"))?;
        Ok(PlayAccount {
            email,
            aas_token,
            device,
        })
    })
    .await
}

/// A signed-in session, reused until the account changes or a call fails.
#[derive(Default)]
pub(super) struct PlayClients {
    current: Mutex<Option<(PlayAccount, Arc<Gpapi>)>>,
}

impl PlayClients {
    async fn client(&self, account: &PlayAccount) -> anyhow::Result<Arc<Gpapi>> {
        let mut current = self.current.lock().await;
        if let Some((a, api)) = current.as_ref()
            && a == account
        {
            return Ok(api.clone());
        }
        let a = account.clone();
        let api = isolated(move || async move {
            let mut api = Gpapi::new(a.device.as_str(), a.email.as_str());
            api.set_aas_token(a.aas_token.as_str());
            api.login()
                .await
                .map_err(|e| anyhow!("signing in to Google Play failed: {e}"))?;
            Ok(api)
        })
        .await?;
        let api = Arc::new(api);
        *current = Some((account.clone(), api.clone()));
        Ok(api)
    }

    /// Forgets the session, so the next call signs in again.
    async fn reset(&self) {
        *self.current.lock().await = None;
    }

    pub(super) async fn latest(&self, account: &PlayAccount, package: &str) -> anyhow::Result<Option<RemoteVersion>> {
        let api = self.client(account).await?;
        let pkg = package.to_string();
        let details = isolated(move || async move { api.details(pkg).await.map_err(|e| anyhow!("{e}")) }).await;
        let details = match details {
            Ok(d) => d,
            Err(e) => {
                self.reset().await;
                bail!("Google Play: {e}");
            }
        };
        let app = details
            .and_then(|d| d.item)
            .and_then(|i| i.details)
            .and_then(|d| d.app_details);
        Ok(app.and_then(|a| {
            Some(RemoteVersion {
                version: a.version_string?,
                version_code: a.version_code,
            })
        }))
    }

    pub(super) async fn download(
        &self,
        http: &reqwest::Client,
        account: &PlayAccount,
        package: &str,
        version: &RemoteVersion,
        dir: &Path,
    ) -> anyhow::Result<PathBuf> {
        let api = self.client(account).await?;
        let code = version.version_code.context("Google Play needs the version code")?;
        let pkg = package.to_string();
        let info =
            isolated(move || async move { api.get_download_info(pkg, Some(code)).await.map_err(|e| anyhow!("{e}")) })
                .await;
        let info = match info {
            Ok(info) => info,
            Err(e) => {
                self.reset().await;
                bail!("Google Play won't deliver {package} {}: {e}", version.version);
            }
        };
        let (base, splits, _obb, _dex) = info;
        let base = base.context("Google Play gave no download link")?;
        let parts = dir.join("play-parts");
        tokio::fs::create_dir_all(&parts).await?;
        let mut files = vec![("base.apk".to_string(), parts.join("base.apk"))];
        fetch_to(http, &base, &files[0].1)
            .await
            .context("downloading from Google Play")?;
        for (name, url) in splits {
            let (Some(name), Some(url)) = (name, url) else { continue };
            let file = format!("split_{}.apk", crate::storage::safe_name(&name));
            let path = parts.join(&file);
            fetch_to(http, &url, &path)
                .await
                .context("downloading a split from Google Play")?;
            files.push((file, path));
        }

        let stem = format!("{package}-{}", crate::storage::safe_name(&version.version));
        if files.len() == 1 {
            let dest = dir.join(format!("{stem}.apk"));
            tokio::fs::rename(&files[0].1, &dest).await?;
            return Ok(dest);
        }
        let dest = dir.join(format!("{stem}.apks"));
        let out = dest.clone();
        tokio::task::spawn_blocking(move || pack(&files, &out)).await??;
        tokio::fs::remove_dir_all(&parts).await.ok();
        Ok(dest)
    }
}

/// Zips split APKs into an .apks (stored: APKs are compressed already).
fn pack(files: &[(String, PathBuf)], dest: &Path) -> anyhow::Result<()> {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(dest)?);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .large_file(true);
    for (name, path) in files {
        zip.start_file(name.as_str(), options)?;
        std::io::copy(&mut std::fs::File::open(path)?, &mut zip)?;
    }
    zip.finish()?;
    Ok(())
}
