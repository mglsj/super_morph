//! Shared HTTP test harness.
#![allow(dead_code)]

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
};

use async_trait::async_trait;
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use supermorph::{
    AppState, Config, app,
    github::{Asset, Downloaded, Release, ReleaseClient},
    metadata::BundleMetadata,
    morphe::PatchTool,
    state::Services,
};
use tempfile::TempDir;
use tower::ServiceExt;

pub struct TestApp {
    pub router: Router,
    pub state: AppState,
    pub github: Arc<FakeGitHub>,
    _dir: TempDir,
}

pub struct Resp {
    pub status: StatusCode,
    pub cookie: Option<String>,
    pub body: Value,
}

pub async fn spawn() -> TestApp {
    let dir = TempDir::new().unwrap();
    let config = Config::for_data_dir(dir.path().to_path_buf());
    let github = Arc::new(FakeGitHub::default());
    let services = Services {
        github: github.clone(),
        patch_tool: Arc::new(FileTool),
    };
    let state = AppState::init_with(config, services).await.unwrap();
    TestApp {
        router: app::router(state.clone()),
        state,
        github,
        _dir: dir,
    }
}

impl TestApp {
    pub async fn call(&self, method: &str, path: &str, body: Option<Value>, cookie: Option<&str>) -> Resp {
        self.call_raw(method, path, body, cookie, true).await
    }

    pub async fn call_raw(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        cookie: Option<&str>,
        csrf: bool,
    ) -> Resp {
        let mut req = Request::builder().method(method).uri(path);
        if csrf {
            req = req.header("x-supermorph-csrf", "1");
        }
        if let Some(c) = cookie {
            req = req.header(header::COOKIE, c);
        }
        let req = match body {
            Some(b) => req
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(b.to_string()))
                .unwrap(),
            None => req.body(Body::empty()).unwrap(),
        };
        let res = self.router.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let cookie = res
            .headers()
            .get(header::SET_COOKIE)
            .map(|v| v.to_str().unwrap().split(';').next().unwrap().to_string());
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        Resp { status, cookie, body }
    }

    /// Completes first-run setup and returns the session cookie.
    pub async fn setup(&self) -> String {
        let r = self
            .call(
                "POST",
                "/api/setup",
                Some(json!({"username":"admin","password":"correct horse"})),
                None,
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
        r.cookie.expect("setup sets a session cookie")
    }
}

/// In-memory GitHub. An asset's bytes are whatever the test registers;
/// with [`FileTool`] they are the bundle's metadata JSON.
#[derive(Default)]
pub struct FakeGitHub {
    releases: Mutex<HashMap<String, Vec<Release>>>,
    files: Mutex<HashMap<String, Vec<u8>>>,
}

impl FakeGitHub {
    /// Adds a release as the newest one for `repo`, with one asset.
    pub fn publish(&self, repo: &str, tag: &str, prerelease: bool, asset: &str, bytes: Vec<u8>) {
        let url = format!("https://fake/{repo}/{tag}/{asset}");
        self.files.lock().unwrap().insert(url.clone(), bytes);
        let release = Release {
            tag_name: tag.into(),
            prerelease,
            draft: false,
            assets: vec![Asset {
                name: asset.into(),
                browser_download_url: url,
                size: 0,
            }],
        };
        self.releases
            .lock()
            .unwrap()
            .entry(repo.into())
            .or_default()
            .insert(0, release);
    }
}

#[async_trait]
impl ReleaseClient for FakeGitHub {
    async fn releases(&self, repo: &str) -> anyhow::Result<Vec<Release>> {
        Ok(self.releases.lock().unwrap().get(repo).cloned().unwrap_or_default())
    }

    async fn release_by_tag(&self, repo: &str, tag: &str) -> anyhow::Result<Release> {
        self.releases(repo)
            .await?
            .into_iter()
            .find(|r| r.tag_name == tag)
            .ok_or_else(|| anyhow::anyhow!("no release {tag}"))
    }

    async fn download(&self, url: &str, dest: &Path) -> anyhow::Result<Downloaded> {
        let bytes = self
            .files
            .lock()
            .unwrap()
            .get(url)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("404 {url}"))?;
        std::fs::write(dest, &bytes)?;
        Ok(Downloaded {
            sha256: hex::encode(Sha256::digest(&bytes)),
            size: bytes.len() as u64,
        })
    }
}

/// "Reads" a bundle whose bytes are its metadata JSON.
pub struct FileTool;

#[async_trait]
impl PatchTool for FileTool {
    async fn dump(&self, bundle: &Path) -> anyhow::Result<BundleMetadata> {
        Ok(serde_json::from_slice(&std::fs::read(bundle)?)?)
    }
}

pub const OFFICIAL_REPO: &str = "MorpheApp/morphe-patches";
pub const OFFICIAL_SIGNER: &str = "g8Ys9leTu2yeixojeR35HrNkK6eOSLpA6nNIizRutqI=";

/// Fake bundle bytes: metadata JSON with one YouTube patch and one universal patch.
pub fn bundle_bytes(version: &str, signer: Option<&str>) -> Vec<u8> {
    json!({
        "schema": 1,
        "signer": signer,
        "signatureError": null,
        "manifest": {"name": "Test Patches", "version": version, "description": null, "source": null,
            "author": null, "website": null, "license": null, "patcherVersion": "1.0.0",
            "requiresNewerPatcher": false},
        "patches": [
            {"name": "Hide ads", "description": "Removes ads.", "default": true, "category": null,
             "compatiblePackages": [{"packageName": "com.google.android.youtube", "name": "YouTube",
                "description": null, "apkFileType": "APK", "appIconColor": "#FF0033", "formFactor": "MOBILE",
                "targets": [{"version": "20.1.0", "isExperimental": false, "minSdk": 26, "description": null}]}],
             "dependencies": [], "options": []},
            {"name": "Change installer source", "description": "Spoofs the installer.", "default": false,
             "category": null, "compatiblePackages": null, "dependencies": [],
             "options": [{"key": "name", "title": "Installer", "description": null, "required": false,
                "type": "String", "default": "com.android.vending",
                "values": [{"label": "Google Play", "value": "com.android.vending"}], "kind": null}]}
        ]
    })
    .to_string()
    .into_bytes()
}

pub const YOUTUBE: &str = "com.google.android.youtube";

/// Fake bundle bytes with the given patches (JSON array of PatchInfo).
pub fn bundle_with(version: &str, signer: Option<&str>, patches: Value) -> Vec<u8> {
    json!({
        "schema": 1, "signer": signer, "signatureError": null,
        "manifest": {"name": "Test Patches", "version": version, "description": null, "source": null,
            "author": null, "website": null, "license": null, "patcherVersion": "1.0.0",
            "requiresNewerPatcher": false},
        "patches": patches
    })
    .to_string()
    .into_bytes()
}

/// A YouTube patch for [`bundle_with`].
pub fn yt_patch(name: &str, default: bool, options: Value) -> Value {
    json!({"name": name, "description": format!("{name} description"), "default": default, "category": null,
        "compatiblePackages": [{"packageName": YOUTUBE, "name": "YouTube", "description": null,
            "apkFileType": "APK", "appIconColor": "#FF0033", "formFactor": "MOBILE", "signatures": null,
            "targets": [{"version": "20.1.0", "versionCodes": null, "isExperimental": false, "minSdk": 26,
                "description": null},
                {"version": "20.2.0", "versionCodes": null, "isExperimental": true, "minSdk": 26,
                "description": null}]}],
        "dependencies": [], "options": options})
}

/// An option for [`yt_patch`].
pub fn option(key: &str, ty: &str, default: Value, kind: Option<&str>) -> Value {
    json!({"key": key, "title": key, "description": null, "required": false, "type": ty, "default": default,
        "values": null, "kind": kind})
}

impl TestApp {
    /// Publishes and pins the official bundle with the given patches.
    pub async fn official_bundle(&self, cookie: &str, tag: &str, patches: Value) {
        self.github.publish(
            OFFICIAL_REPO,
            tag,
            false,
            "p.mpp",
            bundle_with(tag, Some(OFFICIAL_SIGNER), patches),
        );
        let r = self.call("POST", "/api/sources/1/refresh", None, Some(cookie)).await;
        if r.body["pinned_tag"] != tag {
            let r = self
                .call("POST", "/api/sources/1/apply-update", None, Some(cookie))
                .await;
            assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
        }
    }

    /// Sends a multipart file upload.
    pub async fn upload(&self, path: &str, filename: &str, bytes: &[u8], cookie: &str) -> Resp {
        let boundary = "XBOUNDARYX";
        let mut body = Vec::new();
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let req = Request::builder()
            .method("POST")
            .uri(path)
            .header("x-supermorph-csrf", "1")
            .header(header::COOKIE, cookie)
            .header(
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(Body::from(body))
            .unwrap();
        let res = self.router.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        Resp {
            status,
            cookie: None,
            body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        }
    }
}
