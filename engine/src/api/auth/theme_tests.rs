//! The auth page theme reads design tokens without holding the runtime thread.

use super::*;

#[tokio::test]
async fn auth_theme_reads_tokens_off_the_runtime_thread() {
    use sakka_db::theme_assignments::BUILTIN_THEME;
    let tmp = tempfile::TempDir::new().unwrap();
    let theme_dir = tmp.path().join("themes").join(BUILTIN_THEME);
    std::fs::create_dir_all(&theme_dir).unwrap();
    let pool = sakka_db::test_support::pool().await;
    let project = tmp.path().to_path_buf();
    let theme = crate::test_fifo::assert_reads_off_runtime(
        &theme_dir.join("tokens.json"),
        b"{}",
        async move { auth_theme(&pool, &project, "login").await },
    )
    .await;
    assert_eq!(theme.theme, BUILTIN_THEME);
}
