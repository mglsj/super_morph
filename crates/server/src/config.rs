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
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        let data_dir = std::env::var("DATA_DIR").unwrap_or_else(|_| "data".into()).into();
        let bind = std::env::var("BIND")
            .unwrap_or_else(|_| "0.0.0.0:8080".into())
            .parse()
            .map_err(|e| anyhow::anyhow!("invalid BIND: {e}"))?;
        let base_url = std::env::var("BASE_URL").ok().filter(|s| !s.is_empty());
        let web_dir = std::env::var("WEB_DIR").unwrap_or_else(|_| "web/build".into()).into();
        Ok(Self { data_dir, bind, base_url, web_dir })
    }

    /// Defaults rooted at `data_dir`; used by tests.
    pub fn for_data_dir(data_dir: PathBuf) -> Self {
        Self {
            web_dir: data_dir.join("web"),
            data_dir,
            bind: "127.0.0.1:0".parse().unwrap(),
            base_url: None,
        }
    }

    pub fn database_path(&self) -> PathBuf {
        self.data_dir.join("supermorph.db")
    }

    pub fn files_dir(&self) -> PathBuf {
        self.data_dir.join("files")
    }

    pub fn secure_cookies(&self) -> bool {
        self.base_url.as_deref().is_some_and(|u| u.starts_with("https://"))
    }
}

/// Initial admin credentials from `ADMIN_USERNAME` and `ADMIN_PASSWORD`
/// or `ADMIN_PASSWORD_FILE`. Only applied when no admin exists yet.
pub fn admin_bootstrap_from_env() -> anyhow::Result<Option<(Option<String>, String)>> {
    let username = std::env::var("ADMIN_USERNAME").ok().filter(|s| !s.is_empty());
    let password = match (std::env::var("ADMIN_PASSWORD"), std::env::var("ADMIN_PASSWORD_FILE")) {
        (Ok(p), _) if !p.is_empty() => Some(p),
        (_, Ok(path)) if !path.is_empty() => Some(
            std::fs::read_to_string(&path)
                .map_err(|e| anyhow::anyhow!("reading ADMIN_PASSWORD_FILE {path}: {e}"))?
                .trim_end_matches(['\r', '\n'])
                .to_string(),
        ),
        _ => None,
    };
    Ok(password.map(|p| (username, p)))
}
