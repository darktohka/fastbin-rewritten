//! Local filesystem storage.

use std::path::{Path, PathBuf};

use async_trait::async_trait;
use bytes::Bytes;

use super::{Storage, StorageResult};
use crate::error::StorageError;

/// Stores each object as `{location}/{key}`.
#[derive(Debug, Clone)]
pub struct FileStorage {
    location: PathBuf,
}

impl FileStorage {
    /// Create a storage rooted at `location`. The directory is expected to
    /// exist (the factory creates it).
    pub fn new(location: PathBuf) -> Self {
        Self { location }
    }

    /// Join a key onto the storage root, refusing anything that is not
    /// `[A-Za-z0-9_-]{1,64}`. This is the last line of defence against path
    /// traversal in the file backend.
    pub fn path_for(&self, key: &str) -> StorageResult<PathBuf> {
        validate_key(key)?;
        Ok(self.location.join(key))
    }
}

fn validate_key(key: &str) -> StorageResult<()> {
    if key.is_empty()
        || key.len() > 64
        || !key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return Err(StorageError::Invalid(format!("unsafe storage key {key:?}")));
    }
    Ok(())
}

#[async_trait]
impl Storage for FileStorage {
    async fn create(&self, key: &str, data: Bytes) -> StorageResult<()> {
        let path = self.path_for(key)?;
        tokio::fs::write(path, data).await?;
        Ok(())
    }

    async fn get(&self, key: &str) -> StorageResult<Option<Bytes>> {
        let path = self.path_for(key)?;
        match tokio::fs::read(path).await {
            Ok(data) => Ok(Some(Bytes::from(data))),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    async fn exists(&self, key: &str) -> StorageResult<bool> {
        let path = self.path_for(key)?;
        match tokio::fs::metadata(path).await {
            Ok(metadata) => Ok(metadata.is_file()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    async fn delete(&self, key: &str) -> StorageResult<bool> {
        let path = self.path_for(key)?;
        match tokio::fs::remove_file(path).await {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
            Err(error) => Err(error.into()),
        }
    }
}

/// Create the root directory if needed.
pub fn ensure_directory(path: &Path) -> StorageResult<()> {
    std::fs::create_dir_all(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let storage = FileStorage::new(dir.path().to_path_buf());

        assert!(!storage.exists("abc123").await.unwrap());
        assert_eq!(storage.get("abc123").await.unwrap(), None);

        storage
            .create("abc123", Bytes::from_static(b"hello"))
            .await
            .unwrap();
        assert!(storage.exists("abc123").await.unwrap());
        assert_eq!(
            storage.get("abc123").await.unwrap().unwrap(),
            Bytes::from_static(b"hello")
        );

        assert!(storage.delete("abc123").await.unwrap());
        assert!(!storage.exists("abc123").await.unwrap());
        assert!(storage.delete("abc123").await.unwrap());
        assert_eq!(storage.get("abc123").await.unwrap(), None);
    }

    #[test]
    fn rejects_traversal_keys() {
        let storage = FileStorage::new(PathBuf::from("/tmp/storage"));
        for key in ["../x", "a/b", "a\\b", "", "a.b", "a b"] {
            assert!(storage.path_for(key).is_err(), "{key:?} should be rejected");
        }
        assert!(storage.path_for("AbC-123_x").is_ok());
    }
}
