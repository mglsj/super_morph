use std::{path::Path, sync::Arc};

use anyhow::Context;
use object_store::{ObjectStore, ObjectStoreExt, PutPayload, local::LocalFileSystem, path::Path as StorePath};

/// Blob storage for APKs, bundles, option files and logs. Local disk for
/// now; an S3 backend plugs in here later.
#[derive(Clone)]
pub struct Storage {
    pub store: Arc<dyn ObjectStore>,
}

/// `s` with anything but ASCII letters, digits, `-`, `_` and `.` replaced by
/// `_`, for keys and file names.
pub fn safe_name(s: &str) -> String {
    let s: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "-_.".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    s.trim_matches('_').to_string()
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
    /// Streamed in parts, so large APKs aren't held in memory.
    pub async fn put_file(&self, key: &str, file: &Path) -> anyhow::Result<()> {
        use tokio::io::AsyncReadExt;
        let mut f = tokio::fs::File::open(file)
            .await
            .with_context(|| format!("reading {}", file.display()))?;
        let upload = self.store.put_multipart(&Self::parse_key(key)?).await?;
        let mut writer = object_store::WriteMultipart::new(upload);
        let mut buf = vec![0u8; 1 << 20];
        let result: anyhow::Result<()> = async {
            loop {
                let n = f.read(&mut buf).await?;
                if n == 0 {
                    break;
                }
                writer.wait_for_capacity(4).await?;
                writer.write(&buf[..n]);
            }
            Ok(())
        }
        .await;
        match result {
            Ok(()) => {
                writer.finish().await?;
                Ok(())
            }
            Err(e) => {
                let _ = writer.abort().await;
                Err(e)
            }
        }
    }

    /// Stores `bytes` under `key`.
    pub async fn put_bytes(&self, key: &str, bytes: Vec<u8>) -> anyhow::Result<()> {
        self.store.put(&Self::parse_key(key)?, PutPayload::from(bytes)).await?;
        Ok(())
    }

    /// Copies `key` into a local file.
    pub async fn get_to_file(&self, key: &str, dest: &Path) -> anyhow::Result<()> {
        use futures_util::StreamExt;
        use tokio::io::AsyncWriteExt;
        let mut stream = self.store.get(&Self::parse_key(key)?).await?.into_stream();
        let mut file = tokio::fs::File::create(dest)
            .await
            .with_context(|| format!("creating {}", dest.display()))?;
        while let Some(chunk) = stream.next().await {
            file.write_all(&chunk?).await?;
        }
        file.flush().await?;
        Ok(())
    }

    /// Streams `key`, with its size.
    pub async fn get_stream(
        &self,
        key: &str,
    ) -> anyhow::Result<(
        u64,
        futures_util::stream::BoxStream<'static, object_store::Result<bytes::Bytes>>,
    )> {
        let res = self.store.get(&Self::parse_key(key)?).await?;
        Ok((res.meta.size, res.into_stream()))
    }

    /// Reads `key` into memory.
    pub async fn get_bytes(&self, key: &str) -> anyhow::Result<Vec<u8>> {
        Ok(self.store.get(&Self::parse_key(key)?).await?.bytes().await?.to_vec())
    }

    /// Deletes `key`; a missing object is not an error.
    pub async fn delete(&self, key: &str) -> anyhow::Result<()> {
        match self.store.delete(&Self::parse_key(key)?).await {
            Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}
