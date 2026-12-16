use std::{
    collections::HashMap,
    str::FromStr,
    sync::{Arc, Mutex},
};

use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions},
};

use crate::{
    Config,
    github::{GitHub, ReleaseClient},
    metadata::BundleMetadata,
    morphe::{DesktopJar, JavaPatchTool, PatchTool},
    secrets::{self, Secrets},
    storage::Storage,
    stores::{AppStores, HttpStores},
};

/// External systems, swappable in tests.
#[derive(Clone)]
pub struct Services {
    pub github: Arc<dyn ReleaseClient>,
    pub patch_tool: Arc<dyn PatchTool>,
    pub stores: Arc<dyn AppStores>,
}

#[derive(Clone)]
pub struct AppState {
    pub db: SqlitePool,
    pub storage: Storage,
    pub config: Arc<Config>,
    pub services: Services,
    /// Serialises source refreshes so two can't fetch the same bundle.
    pub sources_lock: Arc<tokio::sync::Mutex<()>>,
    /// Serialises making the first admin: by the setup page, or by
    /// restoring a backup (which brings its own).
    pub setup_lock: Arc<tokio::sync::Mutex<()>>,
    /// Parsed bundle metadata by the bundle file's SHA-256.
    pub bundle_cache: Arc<Mutex<HashMap<String, Arc<BundleMetadata>>>>,
    pub activity: Arc<tokio::sync::Notify>,
    pub started: std::time::Instant,
    pub builds: Arc<crate::builds::Builds>,
    pub checks: Arc<crate::automation::Checks>,
    pub repo: Arc<crate::repo::Repo>,
    pub secrets: Arc<Secrets>,
    /// The morphe-desktop jars (also what the Java tool runs).
    pub desktop: Arc<DesktopJar>,
}

impl AppState {
    /// Production setup: real GitHub client and Java tooling.
    pub async fn init(config: Config) -> anyhow::Result<Self> {
        let db = open_db(&config).await?;
        let github: Arc<dyn ReleaseClient> = Arc::new(GitHub::new(config.github_token.clone())?);
        let desktop = desktop_jar(&config, &db, &github);
        let patch_tool = Arc::new(JavaPatchTool {
            java: config.java_bin.clone(),
            helper_jar: config.helper_jar.clone(),
            desktop: desktop.clone(),
        });
        let stores = Arc::new(HttpStores::new()?);
        Self::build(
            config,
            db,
            Services {
                github,
                patch_tool,
                stores,
            },
            desktop,
        )
        .await
    }

    /// Starts the build worker. Call once.
    pub fn start_worker(&self) {
        tokio::spawn(crate::notifications::run(self.clone()));
        tokio::spawn(crate::builds::worker::run(self.clone()));
    }

    /// Starts the scheduled update checks. Call once.
    pub fn start_automation(&self) {
        tokio::spawn(crate::automation::run(self.clone()));
    }

    /// Setup with the given external services (used by tests).
    pub async fn init_with(config: Config, services: Services) -> anyhow::Result<Self> {
        let db = open_db(&config).await?;
        let desktop = desktop_jar(&config, &db, &services.github);
        Self::build(config, db, services, desktop).await
    }

    async fn build(
        mut config: Config,
        db: SqlitePool,
        services: Services,
        desktop: Arc<DesktopJar>,
    ) -> anyhow::Result<Self> {
        // The patcher changes working directory. All paths derived from
        // the data root, including file options in JSON, must survive it.
        config.data_dir = std::path::absolute(&config.data_dir)?;
        let storage = match &config.s3 {
            Some(s3) => Storage::s3(s3)?,
            None => Storage::local(&config.files_dir())?,
        };
        let secrets = Secrets::load(config.secret_key.as_deref(), &config.data_dir)?;
        secrets::encrypt_stored(&db, &secrets).await?;
        std::fs::create_dir_all(config.tmp_dir())?;
        Ok(Self {
            db,
            storage,
            config: Arc::new(config),
            services,
            sources_lock: Default::default(),
            bundle_cache: Default::default(),
            setup_lock: Default::default(),
            activity: Default::default(),
            started: std::time::Instant::now(),
            builds: Default::default(),
            checks: Default::default(),
            repo: Default::default(),
            secrets: Arc::new(secrets),
            desktop,
        })
    }
}

fn desktop_jar(config: &Config, db: &SqlitePool, github: &Arc<dyn ReleaseClient>) -> Arc<DesktopJar> {
    Arc::new(DesktopJar::new(
        db.clone(),
        github.clone(),
        config.tools_dir(),
        config.desktop_jar.clone(),
    ))
}

/// Creates the data directory, then opens and migrates the database.
async fn open_db(config: &Config) -> anyhow::Result<SqlitePool> {
    std::fs::create_dir_all(&config.data_dir)?;
    let options = SqliteConnectOptions::from_str("sqlite:")?
        .filename(config.database_path())
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .foreign_keys(true);
    let db = SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(options)
        .await?;
    sqlx::migrate!("./migrations").run(&db).await?;
    Ok(db)
}
