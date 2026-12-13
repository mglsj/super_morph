//! Running Morphe: the morphe-desktop jar and the metadata helper.

use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, bail};
use async_trait::async_trait;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sqlx::SqlitePool;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, BufReader},
    sync::{Mutex, mpsc},
};
use tokio_util::sync::CancellationToken;
use ts_rs::TS;

use crate::{
    github::{ReleaseClient, pick_release},
    metadata::{BundleMetadata, HELPER_SCHEMA},
};

pub const DESKTOP_REPO: &str = "MorpheApp/morphe-desktop";
const DESKTOP_KIND: &str = "morphe-desktop";
const HELPER_TIMEOUT: Duration = Duration::from_secs(180);

/// What the helper reads from an APK or split-APK bundle.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApkInfo {
    pub package_name: String,
    pub version_name: Option<String>,
    pub version_code: Option<i64>,
    pub min_sdk: Option<i64>,
    /// `universal` when the APK has no native libraries.
    pub architectures: Vec<String>,
    /// An .apkm, .xapk or .apks of split APKs.
    pub is_bundle: bool,
    /// SHA-256 (hex) of the verified signing certificates, oldest first
    /// when the key was rotated. Every APK in a bundle has the same ones.
    #[serde(default)]
    pub signers: Vec<String>,
}

/// A finished (signed) patched APK, as the F-Droid repo describes it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BuiltApk {
    pub package_name: String,
    pub version_name: Option<String>,
    pub version_code: i64,
    pub min_sdk: Option<i64>,
    pub target_sdk: Option<i64>,
    #[serde(default)]
    pub permissions: Vec<String>,
    /// ABIs with native libraries; empty when it has none.
    #[serde(default)]
    pub nativecode: Vec<String>,
    /// SHA-256 (hex) of the signing certificates.
    pub signers: Vec<String>,
}

/// A newly created signing keystore.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewKeystore {
    pub certificate_sha256: String,
}

/// The keystore a build signs with.
#[derive(Debug, Clone)]
pub struct Signing {
    pub keystore: PathBuf,
    pub alias: String,
    pub password: String,
}

/// One `morphe-desktop patch` run.
#[derive(Debug, Clone)]
pub struct PatchRun {
    pub apk: PathBuf,
    pub bundles: Vec<PathBuf>,
    /// Patch enable flags and option values, in morphe-desktop's options file format.
    pub options_file: PathBuf,
    /// Architectures to keep; `None` keeps them all.
    pub keep_abis: Option<Vec<String>>,
    /// Patch even when the APK's version isn't one the patches list.
    pub force: bool,
    pub work_dir: PathBuf,
    pub output: PathBuf,
}

/// The outcome of a patch run, from morphe-desktop's result file.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PatchReport {
    pub success: bool,
    pub package_name: Option<String>,
    pub package_version: Option<String>,
    pub applied_patches: Vec<String>,
    #[ts(type = "Array<unknown>")]
    pub failed_patches: Vec<serde_json::Value>,
    pub failure_reason: Option<String>,
}

/// morphe-desktop's result file (`-r`) as written.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResultFile {
    success: bool,
    package_name: Option<String>,
    package_version: Option<String>,
    #[serde(default)]
    applied_patches: Vec<String>,
    #[serde(default)]
    failed_patches: Vec<serde_json::Value>,
    failure_reason: Option<String>,
}

impl From<ResultFile> for PatchReport {
    fn from(r: ResultFile) -> Self {
        Self {
            success: r.success,
            package_name: r.package_name,
            package_version: r.package_version,
            applied_patches: r.applied_patches,
            failed_patches: r.failed_patches,
            failure_reason: r.failure_reason,
        }
    }
}

/// Runs Morphe: reads bundles and APKs, makes keystores, patches.
#[async_trait]
pub trait PatchTool: Send + Sync {
    async fn dump(&self, bundle: &Path) -> anyhow::Result<BundleMetadata>;
    async fn inspect(&self, apk: &Path) -> anyhow::Result<ApkInfo>;
    async fn new_keystore(&self, path: &Path, alias: &str, password: &str) -> anyhow::Result<NewKeystore>;
    /// The morphe-desktop version builds use.
    async fn version(&self) -> anyhow::Result<String>;
    /// Sets the version code of the unsigned patched APK `apk` (unless
    /// `None`), signs it into `out` and describes the result.
    async fn finish(
        &self,
        apk: &Path,
        out: &Path,
        version_code: Option<i64>,
        signing: &Signing,
    ) -> anyhow::Result<BuiltApk>;
    /// Writes `out`, a jar holding `file` as `entry`, signed with the key
    /// (how F-Droid repo indexes are signed).
    async fn sign_jar(&self, file: &Path, entry: &str, out: &Path, signing: &Signing) -> anyhow::Result<()>;
    /// Patches `run.apk` into an unsigned APK, sending each output line to
    /// `log`. Returns the report even when patching failed; errors mean it
    /// didn't run.
    async fn patch(
        &self,
        run: &PatchRun,
        log: mpsc::UnboundedSender<String>,
        cancel: CancellationToken,
    ) -> anyhow::Result<PatchReport>;
}

/// Finds the active morphe-desktop jar, downloading the latest stable
/// release the first time one is needed.
pub struct DesktopJar {
    db: SqlitePool,
    github: Arc<dyn ReleaseClient>,
    tools_dir: PathBuf,
    /// Fixed jar from `MORPHE_DESKTOP_JAR`; skips downloading.
    override_path: Option<PathBuf>,
    lock: Mutex<()>,
}

impl DesktopJar {
    pub fn new(
        db: SqlitePool,
        github: Arc<dyn ReleaseClient>,
        tools_dir: PathBuf,
        override_path: Option<PathBuf>,
    ) -> Self {
        Self {
            db,
            github,
            tools_dir,
            override_path,
            lock: Mutex::new(()),
        }
    }

    pub async fn path(&self) -> anyhow::Result<PathBuf> {
        Ok(self.active().await?.0)
    }

    /// The jar and its version.
    pub async fn active(&self) -> anyhow::Result<(PathBuf, String)> {
        if let Some(p) = &self.override_path {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            return Ok((p.clone(), format!("custom ({name})")));
        }
        let _guard = self.lock.lock().await;
        let active: Option<(String, String)> =
            sqlx::query_as("SELECT path, version FROM tool_version WHERE kind = ? AND active = 1")
                .bind(DESKTOP_KIND)
                .fetch_optional(&self.db)
                .await?;
        if let Some((path, version)) = active
            && Path::new(&path).is_file()
        {
            return Ok((path.into(), version));
        }

        let releases = self.github.releases(DESKTOP_REPO).await?;
        let (release, asset) =
            pick_release(&releases, false, "-all.jar").context("no morphe-desktop release with an -all.jar asset")?;
        tokio::fs::create_dir_all(&self.tools_dir).await?;
        let dest = self.tools_dir.join(&asset.name);
        let part = dest.with_extension("jar.part");
        tracing::info!(version = %release.tag_name, "downloading morphe-desktop");
        self.github.download(&asset.browser_download_url, &part).await?;
        tokio::fs::rename(&part, &dest).await?;

        let path = dest.to_string_lossy().into_owned();
        let version = release.tag_name.trim_start_matches('v').to_string();
        let mut tx = self.db.begin().await?;
        sqlx::query("UPDATE tool_version SET active = 0 WHERE kind = ?")
            .bind(DESKTOP_KIND)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "INSERT INTO tool_version (kind, version, path, active, installed_at) VALUES (?, ?, ?, 1, unixepoch())
             ON CONFLICT(kind, version) DO UPDATE SET path = excluded.path, active = 1",
        )
        .bind(DESKTOP_KIND)
        .bind(&version)
        .bind(&path)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok((dest, version))
    }
}

/// Morphe through Java: the helper (`java -cp <desktop.jar><sep><helper.jar>`)
/// for metadata and keystores, and `java -jar <desktop.jar> patch` for builds.
pub struct JavaPatchTool {
    pub java: PathBuf,
    pub helper_jar: PathBuf,
    pub desktop: Arc<DesktopJar>,
    /// `-Xmx` for builds.
    pub memory: String,
    pub timeout: Duration,
}

/// The helper prints this next to its JSON; it must match.
#[derive(Deserialize)]
struct Schema {
    schema: u32,
}

impl JavaPatchTool {
    /// Runs a helper command and parses its JSON output.
    async fn helper<T: DeserializeOwned>(&self, args: &[&std::ffi::OsStr], env: &[(&str, &str)]) -> anyhow::Result<T> {
        if !self.helper_jar.is_file() {
            bail!(
                "helper jar not found at {} (build it with helper/build.sh or set HELPER_JAR)",
                self.helper_jar.display()
            );
        }
        let desktop = self.desktop.path().await?;
        let classpath = std::env::join_paths([desktop.as_path(), self.helper_jar.as_path()])?;
        let mut cmd = tokio::process::Command::new(&self.java);
        cmd.arg("-cp")
            .arg(classpath)
            .arg("app.supermorph.helper.Main")
            .args(args);
        for (k, v) in env {
            cmd.env(k, v);
        }
        let child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .with_context(|| format!("starting {}", self.java.display()))?;
        let out = tokio::time::timeout(HELPER_TIMEOUT, child.wait_with_output())
            .await
            .context("the helper timed out")??;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            let last = stderr
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("no output");
            bail!(
                "{}",
                last.trim_start_matches("error: ")
                    .trim_start_matches("java.lang.IllegalArgumentException: ")
            );
        }
        let Schema { schema } = serde_json::from_slice(&out.stdout).context("parsing helper output")?;
        if schema != HELPER_SCHEMA {
            bail!("helper schema {schema} does not match server schema {HELPER_SCHEMA}; rebuild the helper");
        }
        serde_json::from_slice(&out.stdout).context("parsing helper output")
    }
}

#[async_trait]
impl PatchTool for JavaPatchTool {
    async fn dump(&self, bundle: &Path) -> anyhow::Result<BundleMetadata> {
        self.helper(&["dump".as_ref(), bundle.as_os_str()], &[])
            .await
            .context("reading the bundle failed")
    }

    async fn inspect(&self, apk: &Path) -> anyhow::Result<ApkInfo> {
        self.helper(&["inspect".as_ref(), apk.as_os_str()], &[]).await
    }

    async fn new_keystore(&self, path: &Path, alias: &str, password: &str) -> anyhow::Result<NewKeystore> {
        self.helper(
            &["new-keystore".as_ref(), path.as_os_str(), alias.as_ref()],
            &[("SUPERMORPH_KEYSTORE_PASSWORD", password)],
        )
        .await
        .context("creating the signing keystore failed")
    }

    async fn version(&self) -> anyhow::Result<String> {
        Ok(self.desktop.active().await?.1)
    }

    async fn finish(
        &self,
        apk: &Path,
        out: &Path,
        version_code: Option<i64>,
        signing: &Signing,
    ) -> anyhow::Result<BuiltApk> {
        let code = version_code.map_or_else(|| "keep".to_string(), |c| c.to_string());
        self.helper(
            &[
                "finish".as_ref(),
                apk.as_os_str(),
                out.as_os_str(),
                code.as_ref(),
                signing.keystore.as_os_str(),
                signing.alias.as_ref(),
            ],
            &[("SUPERMORPH_KEYSTORE_PASSWORD", &signing.password)],
        )
        .await
        .context("signing the patched APK failed")
    }

    async fn sign_jar(&self, file: &Path, entry: &str, out: &Path, signing: &Signing) -> anyhow::Result<()> {
        let _: Schema = self
            .helper(
                &[
                    "sign-jar".as_ref(),
                    file.as_os_str(),
                    entry.as_ref(),
                    out.as_os_str(),
                    signing.keystore.as_os_str(),
                    signing.alias.as_ref(),
                ],
                &[("SUPERMORPH_KEYSTORE_PASSWORD", &signing.password)],
            )
            .await
            .with_context(|| format!("signing {entry} failed"))?;
        Ok(())
    }

    async fn patch(
        &self,
        run: &PatchRun,
        log: mpsc::UnboundedSender<String>,
        cancel: CancellationToken,
    ) -> anyhow::Result<PatchReport> {
        let desktop = self.desktop.path().await?;
        let result_file = run.work_dir.join("result.json");
        let mut cmd = tokio::process::Command::new(&self.java);
        cmd.arg(format!("-Xmx{}", self.memory))
            .arg("-jar")
            .arg(&desktop)
            .arg("patch");
        for b in &run.bundles {
            cmd.arg("-p").arg(b);
        }
        // Signed by finish, after the version code is set.
        cmd.arg("--options-file")
            .arg(&run.options_file)
            .arg("--unsigned")
            .arg("-t")
            .arg(run.work_dir.join("tmp"))
            .arg("-r")
            .arg(&result_file)
            .arg("-o")
            .arg(&run.output);
        if let Some(abis) = &run.keep_abis {
            cmd.arg(format!("--striplibs={}", abis.join(",")));
        }
        if run.force {
            cmd.arg("--force");
        }
        cmd.arg(&run.apk);
        let mut child = cmd
            .current_dir(&run.work_dir)
            .env("NO_COLOR", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .with_context(|| format!("starting {}", self.java.display()))?;
        let stdout = tokio::spawn(forward_lines(child.stdout.take().context("no stdout")?, log.clone()));
        let stderr = tokio::spawn(forward_lines(child.stderr.take().context("no stderr")?, log.clone()));

        let status = tokio::select! {
            s = child.wait() => s?,
            _ = cancel.cancelled() => {
                child.kill().await.ok();
                bail!("cancelled");
            }
            _ = tokio::time::sleep(self.timeout) => {
                child.kill().await.ok();
                bail!("stopped after {} minutes", self.timeout.as_secs() / 60);
            }
        };
        stdout.await.ok();
        stderr.await.ok();

        match tokio::fs::read(&result_file).await {
            Ok(bytes) => {
                let file: ResultFile = serde_json::from_slice(&bytes).context("parsing the patch result")?;
                let mut report = PatchReport::from(file);
                if let Some(reason) = &mut report.failure_reason
                    && reason.contains("JCE cannot authenticate the provider BC")
                {
                    reason.push_str(
                        " (this Java (Oracle JDK) rejects the signing library; use an OpenJDK build such as Temurin)",
                    );
                }
                Ok(report)
            }
            Err(_) => bail!("morphe-desktop exited with {status} without a result"),
        }
    }
}

/// Sends each line (without ANSI colours) to `log`.
async fn forward_lines(stream: impl AsyncRead + Unpin, log: mpsc::UnboundedSender<String>) {
    let mut lines = BufReader::new(stream).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let _ = log.send(strip_ansi(&line));
    }
}

/// Removes ANSI escape sequences such as colours.
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.peek() == Some(&'[') {
                chars.next();
                // Parameters, then one final byte in @..~.
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_ansi() {
        assert_eq!(strip_ansi("\x1b[31m\x1b[1mError\x1b[21m\x1b[39m\x1b[0m: x"), "Error: x");
        assert_eq!(strip_ansi("plain"), "plain");
    }

    #[test]
    fn reads_the_result_file() {
        let r: ResultFile = serde_json::from_str(
            r#"{"success":false,"outputPath":"x","packageName":"a.b","packageVersion":"1.0","isMount":false,
               "appliedPatches":["A"],"failedPatches":[],"stepResults":[],"failureReason":"Signing failed"}"#,
        )
        .unwrap();
        assert_eq!(r.applied_patches, ["A"]);
        assert_eq!(r.failure_reason.as_deref(), Some("Signing failed"));
    }
}
