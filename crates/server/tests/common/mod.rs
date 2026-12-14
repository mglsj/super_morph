//! Shared HTTP test harness.
#![allow(dead_code)]

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
};

use anyhow::Context;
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
    morphe::{ApkInfo, BuiltApk, CheckedKeystore, NewKeystore, PatchReport, PatchRun, PatchTool, Signing},
    state::Services,
    stores::{AppStores, PlayAccount, RemoteVersion, Store},
};
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

pub struct TestApp {
    pub router: Router,
    pub state: AppState,
    pub github: Arc<FakeGitHub>,
    pub tool: Arc<FileTool>,
    pub stores: Arc<FakeStores>,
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
    let tool = Arc::new(FileTool::default());
    let stores = Arc::new(FakeStores::default());
    let services = Services {
        github: github.clone(),
        patch_tool: tool.clone(),
        stores: stores.clone(),
    };
    let state = AppState::init_with(config, services).await.unwrap();
    state.start_worker();
    TestApp {
        router: app::router(state.clone()),
        state,
        github,
        tool,
        stores,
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

/// What the fake tool saw in one patch run.
#[derive(Debug, Clone)]
pub struct RecordedRun {
    pub options: Value,
    pub keep_abis: Option<Vec<String>>,
    pub force: bool,
    pub bundles: usize,
    /// Option files present in the work directory, by option value path.
    pub files: HashMap<String, Vec<u8>>,
    pub memory: String,
    pub timeout_secs: u64,
}

/// What the fake tool saw when finishing (signing) a patched APK.
#[derive(Debug, Clone)]
pub struct RecordedFinish {
    pub keystore: Vec<u8>,
    pub password: String,
    pub key_password: Option<String>,
    pub version_code: Option<i64>,
}

/// Fake Morphe. A bundle's bytes are its metadata JSON; an APK's bytes
/// are `{"packageName", "versionName"}` JSON. Patching appends
/// `+patched` to the APK; finishing appends `+code<n>` when it sets one. An APK whose JSON has
/// `"hang": true` patches until cancelled; `"fail": "reason"` fails with
/// that reason; `"patchedPackage"` is the package name after patching.
/// Signed jars are `signed:` and the file. Keystores are
/// `keystore:<alias>:<password>[:<key password>]`; finishing writes the icon
/// `icon:<package>`.
#[derive(Default)]
pub struct FileTool {
    pub runs: Mutex<Vec<RecordedRun>>,
    pub finishes: Mutex<Vec<RecordedFinish>>,
    /// Entry names of the jars signed, in order.
    pub jars: Mutex<Vec<String>>,
}

#[async_trait]
impl PatchTool for FileTool {
    async fn dump(&self, bundle: &Path) -> anyhow::Result<BundleMetadata> {
        Ok(serde_json::from_slice(&std::fs::read(bundle)?)?)
    }

    async fn inspect(&self, apk: &Path) -> anyhow::Result<ApkInfo> {
        let v: Value = serde_json::from_slice(&std::fs::read(apk)?).map_err(|_| anyhow::anyhow!("not an APK"))?;
        Ok(ApkInfo {
            package_name: v["packageName"].as_str().unwrap_or_default().into(),
            version_name: v["versionName"].as_str().map(Into::into),
            version_code: v["versionCode"].as_i64(),
            min_sdk: Some(26),
            architectures: vec!["arm64-v8a".into(), "x86".into()],
            is_bundle: false,
            signers: match v["signers"].as_array() {
                Some(a) => a.iter().filter_map(|s| s.as_str().map(Into::into)).collect(),
                None => vec![DEFAULT_SIGNER.into()],
            },
        })
    }

    async fn new_keystore(&self, path: &Path, alias: &str, password: &str) -> anyhow::Result<NewKeystore> {
        std::fs::write(path, format!("keystore:{alias}:{password}"))?;
        Ok(NewKeystore {
            certificate_sha256: hex::encode(Sha256::digest(password)),
        })
    }

    async fn check_keystore(&self, signing: &Signing) -> anyhow::Result<CheckedKeystore> {
        let bytes = std::fs::read(&signing.keystore)?;
        let text = String::from_utf8(bytes.clone()).unwrap_or_default();
        let mut parts = text.strip_prefix("keystore:").context("not a keystore")?.split(':');
        let (alias, password) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
        let key_password = parts.next().unwrap_or(password);
        anyhow::ensure!(password == signing.password, "can't open the keystore: wrong password");
        anyhow::ensure!(
            signing.alias.is_empty() || signing.alias == alias,
            "the keystore has no key named {}",
            signing.alias
        );
        anyhow::ensure!(
            signing.key_password.as_deref().unwrap_or(&signing.password) == key_password,
            "wrong password for the key {alias}"
        );
        Ok(CheckedKeystore {
            alias: alias.into(),
            certificate_sha256: hex::encode(Sha256::digest(&bytes)),
            // Fake keystores whose alias starts with "ec" hold an EC key.
            key_algorithm: if alias.starts_with("ec") { "EC" } else { "RSA" }.into(),
        })
    }

    async fn version(&self) -> anyhow::Result<String> {
        Ok("9.9.9".into())
    }

    async fn finish(
        &self,
        apk: &Path,
        out: &Path,
        version_code: Option<i64>,
        signing: &Signing,
    ) -> anyhow::Result<BuiltApk> {
        let bytes = std::fs::read(apk)?;
        let json_end = bytes.windows(8).position(|w| w == b"+patched").unwrap_or(bytes.len());
        let info: Value = serde_json::from_slice(&bytes[..json_end])?;
        let mut signed = bytes.clone();
        if let Some(code) = version_code {
            signed.extend_from_slice(format!("+code{code}").as_bytes());
        }
        std::fs::write(out, signed)?;
        let keystore = std::fs::read(&signing.keystore)?;
        self.finishes.lock().unwrap().push(RecordedFinish {
            keystore: keystore.clone(),
            password: signing.password.clone(),
            key_password: signing.key_password.clone(),
            version_code,
        });
        let package = info["patchedPackage"]
            .as_str()
            .or(info["packageName"].as_str())
            .unwrap_or_default();
        let icon = format!("{}.icon.png", out.file_name().unwrap().to_string_lossy());
        std::fs::write(out.with_file_name(&icon), format!("icon:{package}"))?;
        Ok(BuiltApk {
            package_name: info["patchedPackage"]
                .as_str()
                .or(info["packageName"].as_str())
                .unwrap_or_default()
                .into(),
            version_name: info["versionName"].as_str().map(Into::into),
            version_code: version_code.or(info["versionCode"].as_i64()).unwrap_or(1),
            min_sdk: Some(26),
            target_sdk: Some(34),
            permissions: vec!["android.permission.INTERNET".into()],
            nativecode: vec!["arm64-v8a".into()],
            signers: vec![hex::encode(Sha256::digest(&keystore))],
            icon: Some(icon),
        })
    }

    async fn sign_jar(&self, file: &Path, entry: &str, out: &Path, signing: &Signing) -> anyhow::Result<()> {
        std::fs::read(&signing.keystore)?;
        let mut bytes = b"signed:".to_vec();
        bytes.extend(std::fs::read(file)?);
        std::fs::write(out, bytes)?;
        self.jars.lock().unwrap().push(entry.into());
        Ok(())
    }

    async fn patch(
        &self,
        run: &PatchRun,
        log: tokio::sync::mpsc::UnboundedSender<String>,
        cancel: CancellationToken,
    ) -> anyhow::Result<PatchReport> {
        let apk = std::fs::read(&run.apk)?;
        let info: Value = serde_json::from_slice(&apk)?;
        let options: Value = serde_json::from_slice(&std::fs::read(&run.options_file)?)?;
        let mut files = HashMap::new();
        for p in options[0]["patches"].as_object().unwrap().values() {
            for v in p["options"].as_object().into_iter().flat_map(|o| o.values()) {
                if let Some(path) = v.as_str().filter(|s| Path::new(s).is_absolute()) {
                    let p = Path::new(path);
                    // A folder: the first file in it.
                    let mut file = p.to_path_buf();
                    while file.is_dir() {
                        file = std::fs::read_dir(&file)?.next().unwrap()?.path();
                    }
                    let bytes = std::fs::read(file)?;
                    files.insert(path.to_string(), bytes);
                }
            }
        }
        self.runs.lock().unwrap().push(RecordedRun {
            options: options.clone(),
            keep_abis: run.keep_abis.clone(),
            force: run.force,
            bundles: run.bundles.len(),
            files,
            memory: run.memory.clone(),
            timeout_secs: run.timeout.as_secs(),
        });
        log.send("INFO: patching".into()).ok();
        if info["hang"] == true {
            cancel.cancelled().await;
            anyhow::bail!("cancelled");
        }
        let applied: Vec<String> = options[0]["patches"]
            .as_object()
            .unwrap()
            .iter()
            .filter(|(_, p)| p["enabled"] == true)
            .map(|(n, _)| n.clone())
            .collect();
        if let Some(reason) = info["fail"].as_str() {
            return Ok(PatchReport {
                success: false,
                failure_reason: Some(reason.into()),
                ..Default::default()
            });
        }
        let mut out = apk;
        out.extend_from_slice(b"+patched");
        std::fs::write(&run.output, out)?;
        log.send("INFO: done".into()).ok();
        Ok(PatchReport {
            success: true,
            package_name: info["packageName"].as_str().map(Into::into),
            package_version: info["versionName"].as_str().map(Into::into),
            applied_patches: applied,
            ..Default::default()
        })
    }
}

/// The signer of fake APKs that don't name one.
pub const DEFAULT_SIGNER: &str = "5dca4cca7f1b8600bce3e36c1f95d9b70eb100ac412f0664193b72c0b61e9443";

/// Fake APK bytes signed with the given certificates.
pub fn signed_apk(package: &str, version: &str, signers: &[&str]) -> Vec<u8> {
    json!({"packageName": package, "versionName": version, "versionCode": version_code(version), "signers": signers})
        .to_string()
        .into_bytes()
}

/// Versions with their file bytes, newest first.
type Offers = Vec<(RemoteVersion, Vec<u8>)>;

/// In-memory app stores. Play offers only the newest version it has.
#[derive(Default)]
pub struct FakeStores {
    /// (store, package) → versions with their file bytes, newest first.
    offers: Mutex<HashMap<(Store, String), Offers>>,
    /// Stores that fail every call.
    pub broken: Mutex<Vec<Store>>,
    /// (store, version) of each download.
    pub downloads: Mutex<Vec<(Store, String)>>,
}

impl FakeStores {
    /// Offers `version` as the newest so far.
    pub fn offer(&self, store: Store, package: &str, version: &str, code: i64, bytes: Vec<u8>) {
        let v = RemoteVersion {
            version: version.into(),
            version_code: Some(code),
        };
        self.offers
            .lock()
            .unwrap()
            .entry((store, package.into()))
            .or_default()
            .insert(0, (v, bytes));
    }

    fn check(&self, store: Store, play: Option<&PlayAccount>) -> anyhow::Result<()> {
        if self.broken.lock().unwrap().contains(&store) {
            anyhow::bail!("store unavailable");
        }
        if store == Store::Play && play.is_none_or(|a| a.aas_token != "aas-token") {
            anyhow::bail!("not signed in");
        }
        Ok(())
    }
}

#[async_trait]
impl AppStores for FakeStores {
    async fn play_sign_in(&self, email: &str, oauth_token: &str, device: &str) -> anyhow::Result<PlayAccount> {
        if oauth_token != "oauth2_4/good" {
            anyhow::bail!("Google rejected the token");
        }
        Ok(PlayAccount {
            email: email.into(),
            aas_token: "aas-token".into(),
            device: device.into(),
        })
    }

    async fn versions(
        &self,
        store: Store,
        package: &str,
        play: Option<&PlayAccount>,
    ) -> anyhow::Result<Vec<RemoteVersion>> {
        self.check(store, play)?;
        let offers = self.offers.lock().unwrap();
        let all = offers.get(&(store, package.to_string()));
        let versions = all.into_iter().flatten().map(|(v, _)| v.clone());
        Ok(match store {
            Store::Play => versions.take(1).collect(),
            Store::Apkpure => versions.collect(),
        })
    }

    async fn download(
        &self,
        store: Store,
        package: &str,
        version: &RemoteVersion,
        play: Option<&PlayAccount>,
        dir: &Path,
    ) -> anyhow::Result<std::path::PathBuf> {
        self.check(store, play)?;
        let bytes = self
            .offers
            .lock()
            .unwrap()
            .get(&(store, package.to_string()))
            .and_then(|o| {
                o.iter()
                    .find(|(v, _)| v.version == version.version)
                    .map(|(_, b)| b.clone())
            })
            .ok_or_else(|| anyhow::anyhow!("no such version"))?;
        self.downloads.lock().unwrap().push((store, version.version.clone()));
        let path = dir.join(format!("{package}-{}.apk", version.version));
        std::fs::write(&path, bytes)?;
        Ok(path)
    }
}

/// Fake APK bytes for [`FileTool`].
pub fn apk(package: &str, version: &str) -> Vec<u8> {
    json!({"packageName": package, "versionName": version, "versionCode": version_code(version)})
        .to_string()
        .into_bytes()
}

/// The version code fake APKs of `version` have: `20.1.0` is 20001000.
pub fn version_code(version: &str) -> i64 {
    version
        .split('.')
        .take(3)
        .map(|p| p.parse::<i64>().unwrap_or(0))
        .chain(std::iter::repeat(0))
        .take(3)
        .fold(0, |acc, n| acc * 1000 + n)
}

pub const OFFICIAL_REPO: &str = "MorpheApp/morphe-patches";
pub const OFFICIAL_SIGNER: &str = "g8Ys9leTu2yeixojeR35HrNkK6eOSLpA6nNIizRutqI=";

/// Fake bundle bytes: metadata JSON with one YouTube patch and one universal patch.
pub fn bundle_bytes(version: &str, signer: Option<&str>) -> Vec<u8> {
    json!({
        "schema": 3,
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
        "schema": 3, "signer": signer, "signatureError": null,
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
    /// Polls until the build has finished and returns it.
    pub async fn wait_build(&self, id: i64, cookie: &str) -> Value {
        for _ in 0..200 {
            let r = self.call("GET", &format!("/api/builds/{id}"), None, Some(cookie)).await;
            let status = r.body["status"].as_str().unwrap_or_default();
            if !matches!(status, "queued" | "running") {
                return r.body;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("build {id} did not finish");
    }

    /// Raw GET, for non-JSON responses.
    pub async fn get_raw(&self, path: &str) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
        self.raw(Request::builder().uri(path).body(Body::empty()).unwrap())
            .await
    }

    /// Raw GET as if sent to `host`.
    pub async fn get_raw_host(&self, path: &str, host: &str) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
        let req = Request::builder()
            .uri(path)
            .header(header::HOST, host)
            .body(Body::empty())
            .unwrap();
        self.raw(req).await
    }

    /// Raw GET with a session.
    pub async fn get_raw_as(&self, path: &str, cookie: &str) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
        let req = Request::builder()
            .uri(path)
            .header(header::COOKIE, cookie)
            .body(Body::empty())
            .unwrap();
        self.raw(req).await
    }

    async fn raw(&self, req: Request<Body>) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
        let res = self.router.clone().oneshot(req).await.unwrap();
        let (parts, body) = res.into_parts();
        (
            parts.status,
            parts.headers,
            body.collect().await.unwrap().to_bytes().to_vec(),
        )
    }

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

    /// Sends a multipart form: (name, file name if a file, bytes) per field.
    pub async fn form(
        &self,
        method: &str,
        path: &str,
        fields: &[(&str, Option<&str>, &[u8])],
        cookie: Option<&str>,
    ) -> Resp {
        let boundary = "XBOUNDARYX";
        let mut body = Vec::new();
        for (name, file, bytes) in fields {
            let filename = file.map(|f| format!("; filename=\"{f}\"")).unwrap_or_default();
            body.extend_from_slice(
                format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"{filename}\r\n\r\n").as_bytes(),
            );
            body.extend_from_slice(bytes);
            body.extend_from_slice(b"\r\n");
        }
        body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
        let mut req = Request::builder()
            .method(method)
            .uri(path)
            .header("x-supermorph-csrf", "1")
            .header(
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            );
        if let Some(c) = cookie {
            req = req.header(header::COOKIE, c);
        }
        let res = self
            .router
            .clone()
            .oneshot(req.body(Body::from(body)).unwrap())
            .await
            .unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        Resp {
            status,
            cookie: None,
            body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        }
    }

    /// POST JSON, returning the raw response.
    pub async fn post_raw(
        &self,
        path: &str,
        body: Value,
        cookie: &str,
    ) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
        let req = Request::builder()
            .method("POST")
            .uri(path)
            .header("x-supermorph-csrf", "1")
            .header(header::COOKIE, cookie)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        self.raw(req).await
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
