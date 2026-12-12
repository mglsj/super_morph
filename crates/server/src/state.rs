use std::{str::FromStr, sync::Arc};

use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions},
};

use crate::{Config, storage::Storage};

#[derive(Clone)]
pub struct AppState {
    pub db: SqlitePool,
    pub storage: Storage,
    pub config: Arc<Config>,
}

impl AppState {
    /// Creates the data directory, opens and migrates the database, and
    /// sets up file storage.
    pub async fn init(config: Config) -> anyhow::Result<Self> {
        std::fs::create_dir_all(&config.data_dir)?;
        let options = SqliteConnectOptions::from_str("sqlite:")?
            .filename(config.database_path())
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .foreign_keys(true);
        let db = SqlitePoolOptions::new().max_connections(8).connect_with(options).await?;
        sqlx::migrate!("./migrations").run(&db).await?;
        let storage = Storage::local(&config.files_dir())?;
        Ok(Self { db, storage, config: Arc::new(config) })
    }
}
