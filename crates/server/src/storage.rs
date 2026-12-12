use std::{path::Path, sync::Arc};

use object_store::{ObjectStore, local::LocalFileSystem};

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
}
