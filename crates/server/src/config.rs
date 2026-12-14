use std::{net::SocketAddr, path::PathBuf};

/// Bootstrap configuration, read from the environment. Everything else
/// lives in the database and is edited in the UI.
#[derive(Clone, Debug)]
pub struct Config {
    pub data_dir: PathBuf,
    pub bind: SocketAddr,
    /// Public base URL, e.g. `http://192.168.1.10:8080`. Used for links in
    /// the F-Droid index and to decide whether cookies are `Secure`.
    pub base_url: Option<String>,
    /// Directory holding the built SvelteKit app.
    pub web_dir: PathBuf,
    /// Java 21+ executable.
    pub java_bin: PathBuf,
    /// The SuperMorph metadata helper (`helper/build/supermorph-helper.jar`).
    pub helper_jar: PathBuf,
    /// Use this morphe-desktop jar instead of downloading one.
    pub desktop_jar: Option<PathBuf>,
    /// Optional GitHub token, to avoid the 60 requests/hour anonymous limit.
    pub github_token: Option<String>,
    /// Java heap for a build (`-Xmx`), e.g. `2g`.
    pub java_memory: String,
    /// Longest a build may run before it is stopped.
    pub build_timeout: std::time::Duration,
    /// Password for a newly generated APK signing keystore; random when unset.
    pub keystore_password: Option<String>,
    /// Encrypts secrets in the database; `DATA_DIR/secret.key` when unset.
    pub secret_key: Option<String>,
    /// Store files in S3 (or MinIO, R2, …) instead of `DATA_DIR/files`.
    pub s3: Option<S3Config>,
}

/// An S3 bucket for files, from `S3_*`.
#[derive(Clone)]
pub struct S3Config {
    pub bucket: String,
    /// Default `us-east-1`; R2 wants `auto`.
    pub region: String,
    /// For S3-compatible stores, e.g. `http://minio:9000`.
    pub endpoint: Option<String>,
    pub access_key_id: Option<String>,
    pub secret_access_key: Option<String>,
    /// Key prefix inside the bucket.
    pub prefix: Option<String>,
}

impl std::fmt::Debug for S3Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("S3Config")
            .field("bucket", &self.bucket)
            .field("region", &self.region)
            .field("endpoint", &self.endpoint)
            .field("prefix", &self.prefix)
            .finish_non_exhaustive()
    }
}

impl S3Config {
    fn from_env() -> Option<Self> {
        Some(Self {
            bucket: env_opt("S3_BUCKET")?,
            region: env_opt("S3_REGION").unwrap_or_else(|| "us-east-1".into()),
            endpoint: env_opt("S3_ENDPOINT"),
            access_key_id: env_opt("S3_ACCESS_KEY_ID"),
            secret_access_key: env_opt("S3_SECRET_ACCESS_KEY"),
            prefix: env_opt("S3_PREFIX"),
        })
    }
}

fn env_opt(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|s| !s.is_empty())
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        let bind = env_opt("BIND")
            .unwrap_or_else(|| "0.0.0.0:8080".into())
            .parse()
            .map_err(|e| anyhow::anyhow!("invalid BIND: {e}"))?;
        Ok(Self {
            data_dir: env_opt("DATA_DIR").unwrap_or_else(|| "data".into()).into(),
            bind,
            base_url: env_opt("BASE_URL"),
            web_dir: env_opt("WEB_DIR").unwrap_or_else(|| "web/build".into()).into(),
            java_bin: env_opt("JAVA_BIN").unwrap_or_else(|| "java".into()).into(),
            helper_jar: env_opt("HELPER_JAR")
                .unwrap_or_else(|| "helper/build/supermorph-helper.jar".into())
                .into(),
            desktop_jar: env_opt("MORPHE_DESKTOP_JAR").map(Into::into),
            github_token: env_opt("GITHUB_TOKEN"),
            java_memory: env_opt("JAVA_MEMORY").unwrap_or_else(|| "2g".into()),
            build_timeout: std::time::Duration::from_secs(
                env_opt("BUILD_TIMEOUT_MINUTES")
                    .map(|m| {
                        m.parse::<u64>()
                            .map_err(|e| anyhow::anyhow!("invalid BUILD_TIMEOUT_MINUTES: {e}"))
                    })
                    .transpose()?
                    .unwrap_or(30)
                    * 60,
            ),
            keystore_password: env_opt("KEYSTORE_PASSWORD"),
            secret_key: env_opt("SECRET_KEY"),
            s3: S3Config::from_env(),
        })
    }

    /// Defaults rooted at `data_dir`; used by tests.
    pub fn for_data_dir(data_dir: PathBuf) -> Self {
        Self {
            web_dir: data_dir.join("web"),
            helper_jar: data_dir.join("helper.jar"),
            data_dir,
            bind: "127.0.0.1:0".parse().unwrap(),
            base_url: None,
            java_bin: "java".into(),
            desktop_jar: None,
            github_token: None,
            java_memory: "1g".into(),
            build_timeout: std::time::Duration::from_secs(60),
            keystore_password: None,
            secret_key: None,
            s3: None,
        }
    }

    pub fn database_path(&self) -> PathBuf {
        self.data_dir.join("supermorph.db")
    }

    pub fn files_dir(&self) -> PathBuf {
        self.data_dir.join("files")
    }

    pub fn tools_dir(&self) -> PathBuf {
        self.data_dir.join("tools")
    }

    /// Working directories of running builds.
    pub fn builds_dir(&self) -> PathBuf {
        self.data_dir.join("work")
    }

    /// Scratch space for downloads in progress.
    pub fn tmp_dir(&self) -> PathBuf {
        self.data_dir.join("tmp")
    }

    pub fn secure_cookies(&self) -> bool {
        self.base_url.as_deref().is_some_and(|u| u.starts_with("https://"))
    }
}

/// Initial admin credentials from `ADMIN_USERNAME` and `ADMIN_PASSWORD`
/// or `ADMIN_PASSWORD_FILE`. Only applied when no admin exists yet.
pub fn admin_bootstrap_from_env() -> anyhow::Result<Option<(Option<String>, String)>> {
    let username = env_opt("ADMIN_USERNAME");
    let password = match (env_opt("ADMIN_PASSWORD"), env_opt("ADMIN_PASSWORD_FILE")) {
        (Some(p), _) => Some(p),
        (None, Some(path)) => Some(
            std::fs::read_to_string(&path)
                .map_err(|e| anyhow::anyhow!("reading ADMIN_PASSWORD_FILE {path}: {e}"))?
                .trim_end_matches(['\r', '\n'])
                .to_string(),
        ),
        _ => None,
    };
    Ok(password.map(|p| (username, p)))
}
