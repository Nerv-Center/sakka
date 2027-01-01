//! Who can read `.secrets.toml` after a save through the mutation store.

use sakka_content::config::SiteConfig;
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// Saves a config with a Git token as a settings request does.
async fn save_token(project: &Path) {
    let pool = sakka_db::test_support::pool().await;
    let path = project.to_owned();
    crate::mutation_store::operation::run(project.to_owned(), pool.clone(), {
        move |operation| async move {
            let mut config = super::load(&path).await?;
            config.git.token = Some("new-git-token".into());
            let mut tx = sakka_db::begin_write(&pool).await?;
            let receipt = sakka_db::filesystem_mutations::record(&mut tx, operation.id()).await?;
            operation.enlist(receipt).await?;
            super::save_journaled(&config, &path, &operation).await?;
            operation.finish(tx.commit().await).await
        }
    })
    .await
    .unwrap();
}

fn project() -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    fs::write(
        project.path().join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"https://example.com\"\n",
    )
    .unwrap();
    project
}

#[tokio::test]
async fn a_new_secrets_file_is_readable_only_by_its_owner() {
    let project = project();
    save_token(project.path()).await;
    assert_eq!(mode(&project.path().join(".secrets.toml")), 0o600);
}

#[tokio::test]
async fn a_save_closes_a_secrets_file_that_other_accounts_can_read() {
    let project = project();
    let config = project.path().join("sakka.toml");
    fs::set_permissions(&config, Permissions::from_mode(0o644)).unwrap();
    let secrets = project.path().join(".secrets.toml");
    fs::write(&secrets, "[git]\ntoken = \"old-git-token\"\n").unwrap();
    fs::set_permissions(&secrets, Permissions::from_mode(0o644)).unwrap();

    save_token(project.path()).await;

    assert_eq!(mode(&secrets), 0o600);
    assert_eq!(mode(&config), 0o644, "sakka.toml keeps its mode");
    let saved = SiteConfig::load(project.path()).unwrap();
    assert_eq!(saved.git.token.as_deref(), Some("new-git-token"));
}
