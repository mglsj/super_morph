use std::{path::Path, sync::Arc};

use anyhow::Context;
use object_store::{ObjectStore, ObjectStoreExt, PutPayload, local::LocalFileSystem, path::Path as StorePath};

/// Blob storage for APKs, bundles, option files and logs. Local disk for
/// now; an S3 backend plugs in here later.
#[derive(Clone)]
pub struct Storage {
    pub store: Arc<dyn ObjectStore>,
}

impl Storage {
    pub fn local(dir: &Path) -> anyhow::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let fs = LocalFileSystem::new_with_prefix(dir)?.with_automatic_cleanup(true);
        Ok(Self { store: Arc::new(fs) })
    }

    fn parse_key(key: &str) -> anyhow::Result<StorePath> {
        StorePath::parse(key).with_context(|| format!("invalid storage key {key}"))
    }

    /// Stores the contents of a local file under `key`.
    pub async fn put_file(&self, key: &str, file: &Path) -> anyhow::Result<()> {
        let bytes = tokio::fs::read(file)
            .await
            .with_context(|| format!("reading {}", file.display()))?;
        self.store.put(&Self::parse_key(key)?, PutPayload::from(bytes)).await?;
        Ok(())
    }

    /// Stores `bytes` under `key`.
    pub async fn put_bytes(&self, key: &str, bytes: Vec<u8>) -> anyhow::Result<()> {
        self.store.put(&Self::parse_key(key)?, PutPayload::from(bytes)).await?;
        Ok(())
    }

    /// Deletes `key`; a missing object is not an error.
    pub async fn delete(&self, key: &str) -> anyhow::Result<()> {
        match self.store.delete(&Self::parse_key(key)?).await {
            Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}
