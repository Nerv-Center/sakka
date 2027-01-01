//! Open a configured existing publication database without creating or migrating it.
use crate::Pool;
use std::path::Path;
/// Builders must fail closed on connection/schema errors instead of reading mutable mirrors.
pub async fn connect(project: &Path) -> anyhow::Result<Pool> {
    #[cfg(feature = "sqlite")]
    {
        let path = project.join(crate::database_files::CONTENT);
        let meta = std::fs::symlink_metadata(&path)?;
        anyhow::ensure!(
            meta.is_file() && !meta.file_type().is_symlink(),
            "Existing database must be a regular file"
        );
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            anyhow::ensure!(
                meta.file_attributes() & 0x400 == 0,
                "Existing database cannot be a reparse point"
            );
        }
        Ok(sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(2)
            .connect_with(
                sqlx::sqlite::SqliteConnectOptions::new()
                    .filename(path)
                    .create_if_missing(false)
                    .busy_timeout(std::time::Duration::from_secs(5))
                    .foreign_keys(true),
            )
            .await?)
    }
    #[cfg(feature = "postgres")]
    {
        let _ = project;
        let url = std::env::var("DATABASE_URL")
            .map_err(|_| anyhow::anyhow!("Database configuration is unavailable"))?;
        Ok(sqlx::postgres::PgPoolOptions::new()
            .max_connections(2)
            .acquire_timeout(std::time::Duration::from_secs(3))
            .connect(&url)
            .await?)
    }
}
