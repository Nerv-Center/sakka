//! Read and write `sakka.toml` without holding a runtime worker.
//!
//! [`SiteConfig::load`] and [`SiteConfig::save`] block on file I/O. Handlers
//! and build steps on the async runtime call these instead, so a slow config
//! file stalls only a blocking-pool thread.

use std::path::Path;

use sakka_content::config::SiteConfig;

/// [`SiteConfig::load`] in spawn_blocking.
pub(crate) async fn load(project_dir: &Path) -> anyhow::Result<SiteConfig> {
    let project_dir = project_dir.to_path_buf();
    tokio::task::spawn_blocking(move || SiteConfig::load(&project_dir)).await?
}

/// [`SiteConfig::save`] in spawn_blocking. The write finishes even if the
/// caller is dropped while it waits.
pub(crate) async fn save(config: &SiteConfig, project_dir: &Path) -> anyhow::Result<()> {
    let (config, project_dir) = (config.clone(), project_dir.to_path_buf());
    tokio::task::spawn_blocking(move || config.save(&project_dir)).await?
}

/// Preserve the configuration's public/secret split under the admitted receipt.
pub(crate) async fn save_journaled(
    config: &SiteConfig,
    project_dir: &Path,
    operation: &crate::mutation_store::operation::Operation,
) -> Result<(), crate::api::ApiError> {
    let staging = operation.stage_directory().await?;
    let (config, stage) = (config.clone(), staging.clone());
    let (public, secrets) = tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
        config.save(&stage)?;
        let public = std::fs::read(stage.join("sakka.toml"))?;
        let secrets = match std::fs::read(stage.join(".secrets.toml")) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        Ok((public, secrets))
    })
    .await??;
    operation
        .write(&project_dir.join("sakka.toml"), &public)
        .await?;
    let path = project_dir.join(".secrets.toml");
    if let Some(secrets) = secrets {
        operation.write_private(&path, &secrets).await?;
    } else if tokio::fs::try_exists(&path).await? {
        operation.remove(&path).await?;
    }
    Ok(())
}

#[cfg(test)]
#[cfg(unix)]
mod secrets_file_tests;

#[cfg(all(test, unix))]
mod tests {
    use crate::test_fifo::{assert_reads_off_runtime, assert_writes_off_runtime};

    #[tokio::test]
    async fn load_reads_the_config_off_the_runtime_thread() {
        let tmp = tempfile::tempdir().unwrap();
        let project = tmp.path().to_path_buf();
        let config = assert_reads_off_runtime(
            &tmp.path().join("sakka.toml"),
            b"title = \"Held\"\nbase_url = \"https://example.com/\"\n",
            async move { super::load(&project).await },
        )
        .await
        .unwrap();
        assert_eq!(config.title, "Held");
        assert_eq!(config.base_url, "https://example.com");
    }

    #[tokio::test]
    async fn save_writes_the_config_off_the_runtime_thread() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join("sakka.toml"),
            "title = \"Held\"\nbase_url = \"https://example.com\"\n",
        )
        .unwrap();
        let mut config = sakka_content::config::SiteConfig::load(tmp.path()).unwrap();
        // Larger than a pipe holds, so a blocking write cannot finish undrained.
        config.description = Some("held ".repeat(64 * 1024));
        let project = tmp.path().to_path_buf();
        let (saved, written) = assert_writes_off_runtime(&tmp.path().join("sakka.toml"), {
            let config = config.clone();
            async move { super::save(&config, &project).await }
        })
        .await;
        saved.unwrap();
        let written: sakka_content::config::SiteConfig =
            toml::from_str(std::str::from_utf8(&written).unwrap()).unwrap();
        assert_eq!(written.description, config.description);
    }
}
