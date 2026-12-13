//! Captured test databases and their copies.

use super::{capture_database, copy_captured_database, pool};

async fn setting(pool: &crate::Pool, key: &str) -> Option<String> {
    sqlx::query_scalar(crate::sq("SELECT value FROM settings WHERE key = $1"))
        .bind(key)
        .fetch_optional(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn copies_of_a_captured_database_hold_its_rows_and_share_no_writes() {
    let original = pool().await;
    sqlx::query(crate::sq(
        "INSERT INTO settings (key, value, updated_at) VALUES ($1, $2, 0)",
    ))
    .bind("captured-check")
    .bind("captured")
    .execute(&original)
    .await
    .unwrap();
    let captured = capture_database(original).await;
    let first = copy_captured_database(&captured).await;
    let second = copy_captured_database(&captured).await;
    assert_eq!(
        setting(&first, "captured-check").await.as_deref(),
        Some("captured")
    );
    assert_eq!(
        setting(&second, "captured-check").await.as_deref(),
        Some("captured")
    );
    sqlx::query(crate::sq("UPDATE settings SET value = $1 WHERE key = $2"))
        .bind("changed")
        .bind("captured-check")
        .execute(&first)
        .await
        .unwrap();
    assert_eq!(
        setting(&first, "captured-check").await.as_deref(),
        Some("changed")
    );
    assert_eq!(
        setting(&second, "captured-check").await.as_deref(),
        Some("captured"),
        "a write to one copy shows in another"
    );
}
