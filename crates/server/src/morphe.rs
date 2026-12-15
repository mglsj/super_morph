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
    /// The app icon the helper wrote next to the APK (a file name), if any.
    /// Stored separately, so not kept in the build record.
    #[serde(default, skip_serializing)]
    pub icon: Option<String>,
}

/// A newly created signing keystore.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewKeystore {
    pub certificate_sha256: String,
}

/// A keystore that was checked to sign.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckedKeystore {
    pub alias: String,
    pub certificate_sha256: String,
    /// `RSA`, `EC` or `DSA`.
    pub key_algorithm: String,
}

/// The keystore a build signs with.
#[derive(Debug, Clone)]
pub struct Signing {
    pub keystore: PathBuf,
    pub alias: String,
    pub password: String,
    /// The key's own password, when it isn't the keystore's.
    pub key_password: Option<String>,
}

impl Signing {
    /// The helper's environment for these passwords.
    fn env(&self) -> Vec<(&'static str, &str)> {
        let mut env = vec![("SUPERMORPH_KEYSTORE_PASSWORD", self.password.as_str())];
        if let Some(k) = &self.key_password {
            env.push(("SUPERMORPH_KEY_PASSWORD", k.as_str()));
        }
        env
    }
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
    /// Java heap (`-Xmx`), e.g. `2g`.
    pub memory: String,
    /// Longest the run may take.
    pub timeout: Duration,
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
    /// Opens an uploaded keystore and test-signs with its key (`signing.alias`,
    /// or its only key when empty).
    async fn check_keystore(&self, signing: &Signing) -> anyhow::Result<CheckedKeystore>;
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

/// morphe-desktop jars: the active one (downloading the latest stable
/// release the first time one is needed), updates and rollbacks. Never
/// changes on its own. Keeps the last few jars installed.
pub struct DesktopJar {
    db: SqlitePool,
    github: Arc<dyn ReleaseClient>,
    tools_dir: PathBuf,
    /// Fixed jar from `MORPHE_DESKTOP_JAR`; skips downloading.
    override_path: Option<PathBuf>,
    lock: Mutex<()>,
}

/// Jars kept installed, the active one included.
const KEEP_JARS: usize = 3;

/// An installed morphe-desktop version.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, TS)]
#[ts(export)]
pub struct ToolVersion {
    pub version: String,
    pub active: bool,
    pub installed_at: i64,
}

/// morphe-desktop as the admin sees it.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct DesktopStatus {
    /// Set when `MORPHE_DESKTOP_JAR` fixes the jar: no updates then.
    pub fixed_jar: Option<String>,
    /// Newest first.
    pub installed: Vec<ToolVersion>,
    /// The latest stable release on GitHub.
    pub latest: Option<String>,
    /// Why the latest release couldn't be looked up.
    pub latest_error: Option<String>,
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
        // Previously installed jars and custom overrides may be relative
        // to the server, while the patch command runs in a job directory.
        Ok(std::path::absolute(self.active().await?.0)?)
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
        let release = self.latest_release().await?;
        self.install(&release).await
    }

    async fn latest_release(&self) -> anyhow::Result<(String, crate::github::Asset)> {
        let releases = self.github.releases(DESKTOP_REPO).await?;
        let (release, asset) =
            pick_release(&releases, false, "-all.jar").context("no morphe-desktop release with an -all.jar asset")?;
        Ok((release.tag_name.trim_start_matches('v').to_string(), asset.clone()))
    }

    /// Downloads a release (unless installed) and makes it the active jar.
    /// Call with `lock` held.
    async fn install(&self, (version, asset): &(String, crate::github::Asset)) -> anyhow::Result<(PathBuf, String)> {
        let dest = match self.installed(version).await? {
            Some(p) => p,
            None => {
                tokio::fs::create_dir_all(&self.tools_dir).await?;
                let dest = self.tools_dir.join(&asset.name);
                let part = dest.with_extension("jar.part");
                tracing::info!(version, "downloading morphe-desktop");
                self.github.download(&asset.browser_download_url, &part).await?;
                tokio::fs::rename(&part, &dest).await?;
                dest
            }
        };
        let path = dest.to_string_lossy().into_owned();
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
        .bind(version)
        .bind(&path)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.remove_old().await?;
        Ok((dest, version.clone()))
    }

    /// Deletes all but the newest installed jars (never the active one).
    async fn remove_old(&self) -> anyhow::Result<()> {
        let old: Vec<(i64, String)> = sqlx::query_as(
            "SELECT id, path FROM tool_version WHERE kind = ?1 AND active = 0 AND id NOT IN
               (SELECT id FROM tool_version WHERE kind = ?1 ORDER BY installed_at DESC, id DESC LIMIT ?2)",
        )
        .bind(DESKTOP_KIND)
        .bind(KEEP_JARS as i64)
        .fetch_all(&self.db)
        .await?;
        for (id, path) in old {
            if let Err(e) = tokio::fs::remove_file(&path).await
                && e.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!(error = ?e, path, "could not delete an old morphe-desktop jar");
                continue;
            }
            sqlx::query("DELETE FROM tool_version WHERE id = ?")
                .bind(id)
                .execute(&self.db)
                .await?;
        }
        Ok(())
    }

    /// Installed versions and the latest release.
    pub async fn status(&self) -> anyhow::Result<DesktopStatus> {
        let installed: Vec<ToolVersion> = sqlx::query_as(
            "SELECT version, active = 1 AS active, installed_at FROM tool_version
             WHERE kind = ? ORDER BY installed_at DESC, id DESC",
        )
        .bind(DESKTOP_KIND)
        .fetch_all(&self.db)
        .await?;
        let (latest, latest_error) = match self.latest_release().await {
            Ok((v, _)) => (Some(v), None),
            Err(e) => (None, Some(format!("{e:#}"))),
        };
        Ok(DesktopStatus {
            fixed_jar: self.override_path.as_ref().map(|p| p.display().to_string()),
            installed,
            latest,
            latest_error,
        })
    }

    /// The jar of an installed version, if its file is still there.
    async fn installed(&self, version: &str) -> anyhow::Result<Option<PathBuf>> {
        let path: Option<String> = sqlx::query_scalar("SELECT path FROM tool_version WHERE kind = ? AND version = ?")
            .bind(DESKTOP_KIND)
            .bind(version)
            .fetch_optional(&self.db)
            .await?;
        Ok(path.map(PathBuf::from).filter(|p| p.is_file()))
    }

    fn ensure_changeable(&self) -> anyhow::Result<()> {
        anyhow::ensure!(self.override_path.is_none(), "MORPHE_DESKTOP_JAR fixes the jar");
        Ok(())
    }

    /// Installs the latest stable release and makes it active.
    pub async fn update(&self) -> anyhow::Result<String> {
        self.ensure_changeable()?;
        let _guard = self.lock.lock().await;
        let release = self.latest_release().await?;
        Ok(self.install(&release).await?.1)
    }

    /// Makes an installed version active (a rollback, or back again).
    /// Returns false when it isn't installed.
    pub async fn activate(&self, version: &str) -> anyhow::Result<bool> {
        self.ensure_changeable()?;
        let _guard = self.lock.lock().await;
        if self.installed(version).await?.is_none() {
            return Ok(false);
        }
        let mut tx = self.db.begin().await?;
        sqlx::query("UPDATE tool_version SET active = (version = ?) WHERE kind = ?")
            .bind(version)
            .bind(DESKTOP_KIND)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(true)
    }
}

/// Morphe through Java: the helper (`java -cp <desktop.jar><sep><helper.jar>`)
/// for metadata and keystores, and `java -jar <desktop.jar> patch` for builds.
pub struct JavaPatchTool {
    pub java: PathBuf,
    pub helper_jar: PathBuf,
    pub desktop: Arc<DesktopJar>,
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

    async fn check_keystore(&self, signing: &Signing) -> anyhow::Result<CheckedKeystore> {
        let alias = if signing.alias.is_empty() {
            "-"
        } else {
            signing.alias.as_str()
        };
        self.helper(
            &["check-keystore".as_ref(), signing.keystore.as_os_str(), alias.as_ref()],
            &signing.env(),
        )
        .await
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
            &signing.env(),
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
                &signing.env(),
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
        cmd.arg(format!("-Xmx{}", run.memory))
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
            _ = tokio::time::sleep(run.timeout) => {
                child.kill().await.ok();
                bail!("stopped after {} minutes", run.timeout.as_secs() / 60);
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
