//! Refresh binary-owned source files under the same journal as API mutations.
//! Only scaffold addon files are replaced; user-authored addon IDs are retained.

use crate::api::ApiError;
use crate::mutation_store::{WriteGate, operation};
use std::path::PathBuf;

pub(super) async fn refresh(
    project: PathBuf,
    pool: sakka_db::Pool,
    gate: WriteGate,
) -> Result<(), ApiError> {
    operation::run_prepared(
        project.clone(),
        pool.clone(),
        gate,
        move |operation| async move {
            let mut tx = sakka_db::begin_write(&pool).await?;
            let receipt = sakka_db::filesystem_mutations::record(&mut tx, operation.id()).await?;
            operation.enlist(receipt).await?;
            let theme = operation.stage_directory().await?;
            let addons = operation.stage_directory().await?;
            let theme_source = theme.clone();
            let addon_source = addons.clone();
            let addon_root = addon_source.join("addons");
            tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
                crate::commands::restore_default_theme_at(&theme_source)?;
                crate::commands::restore_builtin_addons(&addon_source)?;
                Ok(())
            })
            .await??;
            let target = project.join("themes").join(crate::builder::BASE_THEME);
            let legacy = project.join("themes/default");
            if tokio::fs::try_exists(&legacy).await? && !tokio::fs::try_exists(&target).await? {
                operation.move_path(&legacy, &target).await?;
            }
            operation.install_tree(&target, &theme, true).await?;
            let addon_files =
                tokio::task::spawn_blocking(move || -> anyhow::Result<Vec<PathBuf>> {
                    if !addons.join("addons").try_exists()? {
                        return Ok(vec![]);
                    }
                    walkdir::WalkDir::new(addons.join("addons"))
                        .follow_links(false)
                        .into_iter()
                        .filter_map(|entry| match entry {
                            Ok(entry) if entry.file_type().is_file() => {
                                Some(Ok(entry.path().to_owned()))
                            }
                            Ok(_) => None,
                            Err(error) => Some(Err(error.into())),
                        })
                        .collect()
                })
                .await??;
            for source in addon_files {
                let target = project.join("addons").join(
                    source
                        .strip_prefix(&addon_root)
                        .map_err(ApiError::internal_fault)?,
                );
                let bytes = tokio::fs::read(source).await?;
                operation.write(&target, &bytes).await?;
            }
            operation
                .write(
                    &project.join("sakka.typ"),
                    sakka_content::compiler::typst_compiler::SAKKA_HELPERS_LSP.as_bytes(),
                )
                .await?;
            operation.finish(tx.commit().await).await
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn startup_refresh_replaces_builtins_and_keeps_user_addons() {
        let project = tempfile::tempdir().unwrap();
        let custom = project.path().join("addons/custom/addon.toml");
        std::fs::create_dir_all(custom.parent().unwrap()).unwrap();
        std::fs::write(&custom, "unique addon").unwrap();
        let retired = project.path().join("themes/vanilla-base/retired.txt");
        std::fs::create_dir_all(retired.parent().unwrap()).unwrap();
        std::fs::write(&retired, "old builtin").unwrap();
        let pool = sakka_db::test_support::pool().await;
        let gate = crate::mutation_store::recovery::acquire(project.path(), &pool)
            .await
            .unwrap();
        refresh(project.path().to_owned(), pool.clone(), gate)
            .await
            .unwrap();
        assert_eq!(std::fs::read_to_string(custom).unwrap(), "unique addon");
        assert!(!retired.exists());
        assert!(
            project
                .path()
                .join("themes/vanilla-base/theme.toml")
                .is_file()
        );
        assert_eq!(
            std::fs::read(project.path().join("sakka.typ")).unwrap(),
            sakka_content::compiler::typst_compiler::SAKKA_HELPERS_LSP.as_bytes()
        );
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM filesystem_mutation_outcomes")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 0);
    }
}
