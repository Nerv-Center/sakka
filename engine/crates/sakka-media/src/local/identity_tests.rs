//! Mutation workers reject aliases even when API preflight is bypassed.

use super::*;

#[tokio::test]
async fn canonical_new_directories_and_missing_cleanup_are_allowed() {
    let temporary = tempfile::TempDir::new().unwrap();
    let backend = LocalBackend::new(temporary.path());
    backend
        .upload_new("blog/first.png", b"first", "image/png")
        .await
        .unwrap();
    backend
        .rename("blog/first.png", "other/second.png")
        .await
        .unwrap();
    assert_eq!(backend.get("other/second.png").await.unwrap(), b"first");
    backend.delete("missing/absent.png").await.unwrap();
}

#[cfg(windows)]
#[tokio::test]
async fn local_mutations_reject_case_aliases_and_existing_parent_aliases() {
    let temporary = tempfile::TempDir::new().unwrap();
    let backend = LocalBackend::new(temporary.path());
    backend
        .upload_new("Vault/Photo.png", b"private", "image/png")
        .await
        .unwrap();
    assert!(backend.get("Vault/photo.png").await.is_err());
    assert!(backend.delete("Vault/photo.png").await.is_err());
    assert!(
        backend
            .rename("Vault/photo.png", "moved.png")
            .await
            .is_err()
    );
    assert!(
        backend
            .rename("Vault/Photo.png", "vault/moved.png")
            .await
            .is_err()
    );
    assert!(matches!(
        backend
            .upload_new("vault/new.png", b"new", "image/png")
            .await,
        Err(UploadNewError::Rejected(_))
    ));
    assert_eq!(backend.get("Vault/Photo.png").await.unwrap(), b"private");
    assert!(!temporary.path().join("media/Vault/new.png").exists());
}
