//! The content sync waits for post sources without holding the runtime thread.

use crate::test_fifo::assert_reads_off_runtime;

const SOURCE: &str = "---\ntitle = \"Held\"\ndate = \"2026-01-01\"\n---\n= Held\n";

async fn add_space(pool: &sakka_db::Pool, slug: &str, git_remote: Option<&str>) {
    sqlx::query(sakka_db::sq(
        "INSERT INTO spaces(slug, name, git_remote) VALUES($1, $1, $2)",
    ))
    .bind(slug)
    .bind(git_remote)
    .execute(pool)
    .await
    .unwrap();
}

fn sync(
    pool: &sakka_db::Pool,
    project: &std::path::Path,
) -> impl std::future::Future<Output = anyhow::Result<()>> + Send + 'static {
    let (pool, content) = (pool.clone(), project.join("content"));
    async move { sakka_db::posts::sync_from_dir(&pool, &content).await }
}

async fn title(pool: &sakka_db::Pool, space: &str) -> Option<String> {
    sakka_db::posts::find_title(pool, space, "general", "held")
        .await
        .unwrap()
}

#[tokio::test]
async fn sync_reads_post_sources_off_the_runtime_thread() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    add_space(&pool, "held-sync", None).await;
    let dir = tmp.path().join("content/held-sync/general");
    std::fs::create_dir_all(&dir).unwrap();

    let request = sync(&pool, tmp.path());
    assert_reads_off_runtime(&dir.join("held.typ"), SOURCE.as_bytes(), request)
        .await
        .unwrap();
    assert_eq!(title(&pool, "held-sync").await.as_deref(), Some("Held"));
}
