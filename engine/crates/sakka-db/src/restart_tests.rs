//! A reopened content database keeps its rows and continues its identities.

use crate::{posts::PostRow, test_support};
use sakka_content::content::post_visibility::PostVisibility;

fn post(slug: &str, draft: bool, tags: &[&str]) -> PostRow {
    PostRow {
        space: "restart".into(),
        category: "general".into(),
        slug: slug.into(),
        title: slug.into(),
        date: "2026-01-01".into(),
        summary: None,
        draft,
        sticky: false,
        visibility: PostVisibility::Public,
        publish_at: None,
        content_type: "post".into(),
        parent_category: None,
        parent_slug: None,
        tags: serde_json::to_string(tags).unwrap(),
        file_mtime: 0,
        author_id: None,
        license: None,
        cover: None,
    }
}

async fn reference_count(pool: &crate::Pool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM content_references")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn reopened_database_keeps_rows_and_continues_identities() {
    let project = tempfile::TempDir::new().unwrap();
    let pool = test_support::concurrent_pool(project.path()).await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('restart','Restart')")
        .execute(&pool)
        .await
        .unwrap();
    let first = crate::users::create(&pool, "before-restart", "hash", crate::users::Role::User)
        .await
        .unwrap();
    crate::settings::set(&pool, crate::settings::REGISTRATION_OPEN, "true")
        .await
        .unwrap();
    crate::posts::upsert(&pool, &post("published", false, &["rust", "日本語"]))
        .await
        .unwrap();
    crate::posts::upsert(&pool, &post("unfinished", true, &["rust"]))
        .await
        .unwrap();
    let _hold = test_support::hold_fixture(&pool).await;
    pool.close().await;

    let reopened = test_support::reopen(&pool, project.path()).await;
    let user = crate::users::find_by_id(&reopened, first)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(user.username, "before-restart");
    assert_eq!(
        crate::settings::get(&reopened, crate::settings::REGISTRATION_OPEN)
            .await
            .unwrap()
            .as_deref(),
        Some("true")
    );
    let public = crate::posts::list_public(&reopened, 10, 0).await.unwrap();
    assert_eq!(public.len(), 1);
    assert_eq!(public[0].slug, "published");
    assert_eq!(
        serde_json::from_str::<Vec<String>>(&public[0].tags).unwrap(),
        ["rust", "日本語"]
    );
    let tags: std::collections::HashMap<_, _> = crate::posts::list_tags(&reopened)
        .await
        .unwrap()
        .into_iter()
        .collect();
    assert_eq!((tags["rust"], tags["日本語"]), (2, 1));

    let second = crate::users::create(&reopened, "after-restart", "hash", crate::users::Role::User)
        .await
        .unwrap();
    assert!(second > first, "{second} must follow {first}");
    assert!(
        crate::users::find_by_id(&reopened, first)
            .await
            .unwrap()
            .is_some()
    );

    // Startup data upgrades run on every open and leave upgraded rows alone.
    let references = reference_count(&reopened).await;
    let again = test_support::reopen(&reopened, project.path()).await;
    assert_eq!(reference_count(&again).await, references);
}
