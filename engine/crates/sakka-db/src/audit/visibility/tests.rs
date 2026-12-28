use crate::audit::{actions, log};

#[tokio::test]
async fn every_event_naming_a_post_has_a_scope_key() {
    let pool = crate::test_support::pool().await;
    for (action, id) in [
        (actions::POST_CREATE, "blog/news/a"),
        (actions::POST_UPDATE, "missing/news/b"),
        (actions::POST_DELETE, "noslash"),
    ] {
        log(&pool, None, action, Some("post"), Some(id), None, None)
            .await
            .unwrap();
    }
    log(&pool, None, actions::USER_LOGIN, None, None, None, None)
        .await
        .unwrap();

    let addressed: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM audit_log WHERE post_space IS NOT NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
    let unscoped_posts: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE post_space IS NOT NULL AND scope_key = ''",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let empty: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM audit_log WHERE scope_key = ''")
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(addressed, 2);
    assert_eq!(unscoped_posts, 0);
    assert_eq!(empty, 1, "only the sign-in event is instance-wide");
}
