//! APKPure's app API, as used by EFF's apkeep. Unofficial: it answers a
//! protobuf-like blob that is read with regular expressions, the same way
//! apkeep does. Each version record is followed by its download link.

use std::{
    path::{Path, PathBuf},
    sync::LazyLock,
};

use anyhow::{Context, bail};
use base64::Engine;
use regex::bytes::Regex;

use super::{RemoteVersion, fetch_to, sort_newest_first};

const VERSIONS_URL: &str = "https://api.pureapk.com/m/v3/cms/app_version?hl=en-US&package_name=";

/// `21.23.492:(<sha1 hex>…` starts a version record.
static VERSION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([[:alnum:]\.\-]+):\([[:xdigit:]]{40,}").unwrap());
/// `APKJ` or `XAPKJ`, two raw bytes (hence byte mode), then the download URL.
static LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s-u)(X?APKJ)..(https?://(?:www\.)?[-a-zA-Z0-9@:%._\+~#=]{1,256}\.[a-zA-Z0-9()]{1,6}\b[-a-zA-Z0-9()@:%_\+.~#?&/=]*)")
        .unwrap()
});

/// One downloadable file of a version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Link {
    pub version: String,
    pub version_code: Option<i64>,
    pub bundle: bool,
    pub url: String,
}

async fn fetch(http: &reqwest::Client, package: &str) -> anyhow::Result<Vec<u8>> {
    let res = http
        .get(format!("{VERSIONS_URL}{package}"))
        .header("x-cv", "3172501")
        .header("x-sv", "29")
        .header("x-abis", "arm64-v8a,armeabi-v7a,armeabi,x86,x86_64")
        .header("x-gp", "1")
        .timeout(std::time::Duration::from_secs(60))
        .send()
        .await
        .context("asking APKPure for versions")?;
    if !res.status().is_success() {
        bail!("APKPure answered {}", res.status());
    }
    Ok(res.bytes().await?.to_vec())
}

/// Reads the download links from a versions response. "-SECONDARY"
/// entries (alternative builds) are skipped.
pub(super) fn parse(body: &[u8]) -> Vec<Link> {
    let mut out = Vec::new();
    for v in VERSION.captures_iter(body) {
        let version = String::from_utf8_lossy(&v[1]).into_owned();
        if version.ends_with("-SECONDARY") {
            continue;
        }
        let Some(link) = LINK.captures_at(body, v.get(0).unwrap().end()) else {
            continue;
        };
        let url = String::from_utf8_lossy(&link[2]).into_owned();
        out.push(Link {
            version_code: version_code(&url),
            bundle: &link[1] == b"XAPKJ",
            url,
            version,
        });
    }
    out
}

/// The version code inside a link: its path ends in base64 of
/// `<package>_<version code>_<hash>`.
fn version_code(url: &str) -> Option<i64> {
    let token = url.split('?').next()?.rsplit('/').next()?;
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(token).ok()?;
    let text = String::from_utf8(raw).ok()?;
    let mut parts = text.rsplitn(3, '_');
    parts.next()?;
    parts.next()?.parse().ok()
}

pub(super) async fn versions(http: &reqwest::Client, package: &str) -> anyhow::Result<Vec<RemoteVersion>> {
    let mut versions: Vec<RemoteVersion> = Vec::new();
    for l in parse(&fetch(http, package).await?) {
        if !versions.iter().any(|v| v.version == l.version) {
            versions.push(RemoteVersion {
                version: l.version,
                version_code: l.version_code,
            });
        }
    }
    sort_newest_first(&mut versions);
    Ok(versions)
}

pub(super) async fn download(
    http: &reqwest::Client,
    package: &str,
    version: &RemoteVersion,
    dir: &Path,
) -> anyhow::Result<PathBuf> {
    // Links expire, so look the version up again.
    let links = parse(&fetch(http, package).await?);
    let link = links
        .iter()
        .find(|l| l.version == version.version)
        .with_context(|| format!("APKPure no longer offers version {}", version.version))?;
    let dest = dir.join(format!(
        "{package}-{}.{}",
        version.version,
        if link.bundle { "xapk" } else { "apk" }
    ));
    fetch_to(http, &link.url, &dest)
        .await
        .context("downloading from APKPure")?;
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(version: &str, kind: &str, token: &str) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(b"\x0a\x12");
        b.extend_from_slice(version.as_bytes());
        b.extend_from_slice(b":(24bb24c05e47e0aefa68a58a766179d9b613a600A\xff\x01junk");
        b.extend_from_slice(kind.as_bytes());
        b.extend_from_slice(b"\x12\x80https://download.pureapk.com/b/APK/");
        b.extend_from_slice(token.as_bytes());
        b.extend_from_slice(b"?_fn=x&as=1\x00\x01");
        b
    }

    /// Talks to the real API: `cargo test -- --ignored live_apkpure`.
    #[tokio::test]
    #[ignore]
    async fn live_apkpure() {
        let http = reqwest::Client::new();
        let v = versions(&http, "com.google.android.youtube").await.unwrap();
        println!("{} versions, newest {:?}", v.len(), &v[..3]);
        assert!(v.iter().any(|v| v.version == "21.23.492" && v.version_code.is_some()));
    }

    #[test]
    fn parses_versions_and_links() {
        let token =
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode("com.google.android.youtube_1561177001_1d7f9162");
        let mut body = record("21.23.492", "APKJ", &token);
        body.extend(record("21.50.522-SECONDARY", "APKJ", &token));
        body.extend(record("21.49.127", "XAPKJ", "bm90IGEgdG9rZW4"));
        let links = parse(&body);
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].version, "21.23.492");
        assert_eq!(links[0].version_code, Some(1561177001));
        assert!(!links[0].bundle);
        assert!(links[0].url.ends_with("?_fn=x&as=1"), "{}", links[0].url);
        assert_eq!(links[1].version, "21.49.127");
        assert!(links[1].bundle);
        assert_eq!(links[1].version_code, None);
    }
}
