//! App stores that original APKs are downloaded from: Google Play (the
//! latest version only, needs an account) and APKPure (older versions,
//! unofficial API). Downloads are only trusted after their signing
//! certificate matches the app's pinned one (see `apk_files`).

mod apkpure;
mod play;

use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use async_trait::async_trait;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type, TS)]
#[serde(rename_all = "lowercase")]
#[sqlx(rename_all = "lowercase")]
#[ts(export)]
pub enum Store {
    Play,
    Apkpure,
}

impl Store {
    pub fn label(self) -> &'static str {
        match self {
            Store::Play => "Google Play",
            Store::Apkpure => "APKPure",
        }
    }
}

/// A version a store offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteVersion {
    pub version: String,
    pub version_code: Option<i64>,
}

/// The Google Play account APKs are downloaded with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayAccount {
    pub email: String,
    /// Long-lived token from the one-time OAuth exchange.
    pub aas_token: String,
    /// Device profile Play serves splits for (gpapi codename).
    pub device: String,
}

/// Device profile used when none is chosen: an arm64 Pixel.
/// Why Google Play can't be used.
pub const NO_PLAY_ACCOUNT: &str = "no Google Play account is set up (Settings)";

pub const DEFAULT_PLAY_DEVICE: &str = "px_9a";

/// Device profiles (gpapi codenames) Play can be asked to serve for. The
/// device decides the splits: CPU architecture, screen density, language.
pub const PLAY_DEVICES: &[(&str, &str)] = &[
    ("px_9a", "Pixel 9a (arm64)"),
    ("sm_s25u", "Galaxy S25 Ultra (arm64)"),
    ("px_tablet", "Pixel Tablet (arm64)"),
    ("google_kiwi_x86_64", "Google Play Games on PC (x86_64)"),
];

/// Talks to the stores. Swapped for a fake in tests.
#[async_trait]
pub trait AppStores: Send + Sync {
    /// Exchanges the one-time `oauth_token` cookie for a long-lived AAS
    /// token and checks the account can log in.
    async fn play_sign_in(&self, email: &str, oauth_token: &str, device: &str) -> anyhow::Result<PlayAccount>;

    /// Versions `store` offers for `package`, newest first. Play offers only
    /// the latest; `play` is needed for it.
    async fn versions(
        &self,
        store: Store,
        package: &str,
        play: Option<&PlayAccount>,
    ) -> anyhow::Result<Vec<RemoteVersion>>;

    /// Downloads `version` into `dir` and returns the file: an .apk, or for
    /// split APKs an .apks/.xapk bundle.
    async fn download(
        &self,
        store: Store,
        package: &str,
        version: &RemoteVersion,
        play: Option<&PlayAccount>,
        dir: &Path,
    ) -> anyhow::Result<PathBuf>;
}

/// The real stores.
pub struct HttpStores {
    http: reqwest::Client,
    play: play::PlayClients,
}

impl HttpStores {
    pub fn new() -> anyhow::Result<Self> {
        let http = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(20))
            .build()?;
        Ok(Self {
            http,
            play: Default::default(),
        })
    }
}

#[async_trait]
impl AppStores for HttpStores {
    async fn play_sign_in(&self, email: &str, oauth_token: &str, device: &str) -> anyhow::Result<PlayAccount> {
        play::sign_in(email, oauth_token, device).await
    }

    async fn versions(
        &self,
        store: Store,
        package: &str,
        play: Option<&PlayAccount>,
    ) -> anyhow::Result<Vec<RemoteVersion>> {
        match store {
            Store::Play => {
                let account = play.context("no Google Play account is set up (Settings)")?;
                self.play
                    .latest(account, package)
                    .await
                    .map(|v| v.into_iter().collect())
            }
            Store::Apkpure => apkpure::versions(&self.http, package).await,
        }
    }

    async fn download(
        &self,
        store: Store,
        package: &str,
        version: &RemoteVersion,
        play: Option<&PlayAccount>,
        dir: &Path,
    ) -> anyhow::Result<PathBuf> {
        match store {
            Store::Play => {
                let account = play.context("no Google Play account is set up (Settings)")?;
                self.play.download(&self.http, account, package, version, dir).await
            }
            Store::Apkpure => apkpure::download(&self.http, package, version, dir).await,
        }
    }
}

/// Longest a single file download may take.
const DOWNLOAD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30 * 60);

/// Streams `url` into `dest`.
async fn fetch_to(http: &reqwest::Client, url: &str, dest: &Path) -> anyhow::Result<()> {
    let res = http
        .get(url)
        .timeout(DOWNLOAD_TIMEOUT)
        .send()
        .await
        .context("downloading")?;
    if !res.status().is_success() {
        bail!("download failed with {}", res.status());
    }
    let mut file = tokio::fs::File::create(dest).await?;
    let mut stream = res.bytes_stream();
    while let Some(chunk) = stream.next().await {
        file.write_all(&chunk.context("downloading")?).await?;
    }
    file.flush().await?;
    Ok(())
}

/// Newest first, by version, then version code.
fn sort_newest_first(versions: &mut [RemoteVersion]) {
    versions.sort_by(|a, b| {
        crate::metadata::compare_versions(&b.version, &a.version).then(b.version_code.cmp(&a.version_code))
    });
}
