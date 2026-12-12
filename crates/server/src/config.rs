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
