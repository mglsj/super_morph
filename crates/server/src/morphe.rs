//! Running Morphe: the morphe-desktop jar and the metadata helper.

use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, bail};
use async_trait::async_trait;
use sqlx::SqlitePool;
use tokio::sync::Mutex;

use crate::{
    github::{ReleaseClient, pick_release},
    metadata::{BundleMetadata, HELPER_SCHEMA},
};

pub const DESKTOP_REPO: &str = "MorpheApp/morphe-desktop";
const DESKTOP_KIND: &str = "morphe-desktop";
const HELPER_TIMEOUT: Duration = Duration::from_secs(180);

/// Reads patch bundle metadata.
#[async_trait]
pub trait PatchTool: Send + Sync {
    async fn dump(&self, bundle: &Path) -> anyhow::Result<BundleMetadata>;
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
        if let Some(p) = &self.override_path {
            return Ok(p.clone());
        }
        let _guard = self.lock.lock().await;
        let active: Option<(String,)> = sqlx::query_as("SELECT path FROM tool_version WHERE kind = ? AND active = 1")
            .bind(DESKTOP_KIND)
            .fetch_optional(&self.db)
            .await?;
        if let Some((path,)) = active
            && Path::new(&path).is_file()
        {
            return Ok(path.into());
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
        .bind(release.tag_name.trim_start_matches('v'))
        .bind(&path)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(dest)
    }
}

/// Runs `java -cp <desktop.jar><sep><helper.jar> app.supermorph.helper.Main dump <bundle>`.
pub struct JavaPatchTool {
    pub java: PathBuf,
    pub helper_jar: PathBuf,
    pub desktop: Arc<DesktopJar>,
}

#[async_trait]
impl PatchTool for JavaPatchTool {
    async fn dump(&self, bundle: &Path) -> anyhow::Result<BundleMetadata> {
        if !self.helper_jar.is_file() {
            bail!(
                "helper jar not found at {} (build it with helper/build.sh or set HELPER_JAR)",
                self.helper_jar.display()
            );
        }
        let desktop = self.desktop.path().await?;
        let classpath = std::env::join_paths([desktop.as_path(), self.helper_jar.as_path()])?;
        let child = tokio::process::Command::new(&self.java)
            .arg("-cp")
            .arg(classpath)
            .arg("app.supermorph.helper.Main")
            .arg("dump")
            .arg(bundle)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .with_context(|| format!("starting {}", self.java.display()))?;
        let out = tokio::time::timeout(HELPER_TIMEOUT, child.wait_with_output())
            .await
            .context("reading the bundle timed out")??;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            let last = stderr
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("no output");
            bail!("reading the bundle failed ({}): {last}", out.status);
        }
        let meta: BundleMetadata = serde_json::from_slice(&out.stdout).context("parsing helper output")?;
        if meta.schema != HELPER_SCHEMA {
            bail!(
                "helper schema {} does not match server schema {HELPER_SCHEMA}",
                meta.schema
            );
        }
        Ok(meta)
    }
}
