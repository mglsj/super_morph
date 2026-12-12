//! GitHub releases: listing and downloading assets.

use std::path::Path;

use anyhow::{Context, bail};
use async_trait::async_trait;
use futures_util::StreamExt;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

#[derive(Debug, Clone, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Asset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Debug, Clone)]
pub struct Downloaded {
    pub sha256: String,
    pub size: u64,
}

impl Release {
    pub fn asset_ending_with(&self, suffix: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name.ends_with(suffix))
    }
}

#[async_trait]
pub trait ReleaseClient: Send + Sync {
    /// Releases, newest first.
    async fn releases(&self, repo: &str) -> anyhow::Result<Vec<Release>>;
    async fn release_by_tag(&self, repo: &str, tag: &str) -> anyhow::Result<Release>;
    /// Streams `url` to `dest`, hashing as it goes.
    async fn download(&self, url: &str, dest: &Path) -> anyhow::Result<Downloaded>;
}

/// Newest non-draft release with an asset ending in `suffix`, skipping
/// pre-releases unless `prerelease` is set.
pub fn pick_release<'a>(releases: &'a [Release], prerelease: bool, suffix: &str) -> Option<(&'a Release, &'a Asset)> {
    releases
        .iter()
        .filter(|r| !r.draft && (prerelease || !r.prerelease))
        .find_map(|r| r.asset_ending_with(suffix).map(|a| (r, a)))
}

/// A GitHub repository, `owner/name`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoRef {
    pub owner: String,
    pub name: String,
}

impl std::fmt::Display for RepoRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.owner, self.name)
    }
}

impl RepoRef {
    /// Accepts `owner/name`, `github.com/owner/name` or a full GitHub URL
    /// (optionally ending in `.git` or `/`).
    pub fn parse(input: &str) -> Option<Self> {
        parse_owner_name(input).map(|(owner, name)| Self { owner, name })
    }
}

fn parse_owner_name(input: &str) -> Option<(String, String)> {
    let s = input.trim();
    let s = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
        .unwrap_or(s);
    let s = s.strip_prefix("www.").unwrap_or(s);
    let s = s.strip_prefix("github.com/").unwrap_or(s);
    let s = s.trim_end_matches('/');
    let s = s.strip_suffix(".git").unwrap_or(s);
    let mut parts = s.split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let valid = |p: &str| {
        !p.is_empty() && p != "." && p != ".." && p.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    (valid(owner) && valid(name)).then(|| (owner.to_string(), name.to_string()))
}

/// Largest asset we will download (patch bundles and tool jars are ~20-50 MB).
pub const MAX_DOWNLOAD_BYTES: u64 = 512 * 1024 * 1024;
/// Upper bound for a whole download, so a stalled transfer cannot hold locks forever.
const DOWNLOAD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// Percent-encodes everything but RFC 3986 unreserved characters.
pub fn encode_path_segment(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub struct GitHub {
    http: reqwest::Client,
    token: Option<String>,
}

impl GitHub {
    pub fn new(token: Option<String>) -> anyhow::Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent(concat!("supermorph/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(std::time::Duration::from_secs(15))
            .build()?;
        Ok(Self { http, token })
    }

    fn api(&self, path: &str) -> reqwest::RequestBuilder {
        let req = self
            .http
            .get(format!("https://api.github.com{path}"))
            .header("accept", "application/vnd.github+json")
            .timeout(std::time::Duration::from_secs(30));
        match &self.token {
            Some(t) => req.bearer_auth(t),
            None => req,
        }
    }

    async fn get_json<T: serde::de::DeserializeOwned>(&self, path: &str) -> anyhow::Result<T> {
        let res = self
            .api(path)
            .send()
            .await
            .with_context(|| format!("GitHub request {path}"))?;
        let status = res.status();
        if !status.is_success() {
            let remaining = res
                .headers()
                .get("x-ratelimit-remaining")
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned);
            if remaining.as_deref() == Some("0") {
                bail!("GitHub rate limit reached; set GITHUB_TOKEN or try again later");
            }
            bail!("GitHub returned {status} for {path}");
        }
        Ok(res.json().await?)
    }
}

#[async_trait]
impl ReleaseClient for GitHub {
    async fn releases(&self, repo: &str) -> anyhow::Result<Vec<Release>> {
        self.get_json(&format!("/repos/{repo}/releases?per_page=30")).await
    }

    async fn release_by_tag(&self, repo: &str, tag: &str) -> anyhow::Result<Release> {
        self.get_json(&format!("/repos/{repo}/releases/tags/{}", encode_path_segment(tag)))
            .await
    }

    async fn download(&self, url: &str, dest: &Path) -> anyhow::Result<Downloaded> {
        let res = self
            .http
            .get(url)
            .timeout(DOWNLOAD_TIMEOUT)
            .send()
            .await
            .with_context(|| format!("downloading {url}"))?;
        if !res.status().is_success() {
            bail!("download of {url} failed with {}", res.status());
        }
        let mut file = tokio::fs::File::create(dest).await?;
        let mut hasher = Sha256::new();
        let mut size = 0u64;
        let mut stream = res.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.with_context(|| format!("downloading {url}"))?;
            hasher.update(&chunk);
            size += chunk.len() as u64;
            if size > MAX_DOWNLOAD_BYTES {
                bail!(
                    "{url} is larger than {} MB; refusing to download",
                    MAX_DOWNLOAD_BYTES / 1024 / 1024
                );
            }
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        Ok(Downloaded {
            sha256: hex::encode(hasher.finalize()),
            size,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel(tag: &str, pre: bool, draft: bool, assets: &[&str]) -> Release {
        Release {
            tag_name: tag.into(),
            prerelease: pre,
            draft,
            assets: assets
                .iter()
                .map(|n| Asset {
                    name: (*n).into(),
                    browser_download_url: format!("https://x/{n}"),
                    size: 1,
                })
                .collect(),
        }
    }

    #[test]
    fn picks_newest_matching_release() {
        let rs = vec![
            rel("v3-dev", true, false, &["p.mpp"]),
            rel("v2.9", false, true, &["p.mpp"]),
            rel("v2.8", false, false, &["notes.txt"]),
            rel("v2.7", false, false, &["patches-2.7.mpp"]),
        ];
        assert_eq!(pick_release(&rs, false, ".mpp").unwrap().0.tag_name, "v2.7");
        assert_eq!(pick_release(&rs, true, ".mpp").unwrap().0.tag_name, "v3-dev");
        assert!(pick_release(&rs, false, ".jar").is_none());
    }

    #[test]
    fn encodes_path_segments() {
        assert_eq!(encode_path_segment("v2.6.0-dev.11"), "v2.6.0-dev.11");
        assert_eq!(encode_path_segment("a/b c?#"), "a%2Fb%20c%3F%23");
    }

    #[test]
    fn parses_repo_inputs() {
        for input in [
            "MorpheApp/morphe-patches",
            "https://github.com/MorpheApp/morphe-patches",
            "https://github.com/MorpheApp/morphe-patches/",
            "github.com/MorpheApp/morphe-patches.git",
            "  https://www.github.com/MorpheApp/morphe-patches.git ",
        ] {
            let repo = RepoRef::parse(input).unwrap_or_else(|| panic!("{input}"));
            assert_eq!(repo.to_string(), "MorpheApp/morphe-patches");
            assert_eq!(repo.name, "morphe-patches");
        }
        for bad in [
            "",
            "justone",
            "a/b/c",
            "https://github.com/a/b/tree/main",
            "a/../b",
            "../x",
            "a/b c",
        ] {
            assert_eq!(RepoRef::parse(bad), None, "{bad}");
        }
    }
}
