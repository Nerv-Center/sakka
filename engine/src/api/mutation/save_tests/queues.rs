//! Queue submissions survive the response and wait for source access off the request path.

use super::*;
use crate::api::rbac_http_test::{grant_space_role, put_request, seed_space};

#[tokio::test]
async fn library_save_submits_root_commit_without_waiting() {
    let (tmp, state, _, session) = operator().await;
    themes::enable_git(tmp.path());
    let path = "lib/label.typ";
    let content = "#let label = [News]";
    let request = put_request("/lib/label", Some(&session), json!({"content": content}));

    let (next, body) = saved_with_next_writer(&state, request).await;
    assert_eq!(body["content"], content);
    assert_eq!(
        std::fs::read_to_string(tmp.path().join(path)).unwrap(),
        content
    );
    assert!(
        sakka_git::file_history(tmp.path(), path, 1)
            .unwrap()
            .is_empty()
    );
    drop(next);

    themes::assert_root_commit(tmp.path(), path, "Update lib module: label").await;
}

#[tokio::test]
async fn category_creation_submits_space_commit_without_waiting() {
    let (tmp, state, author, session) = operator().await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    grant_space_role(&state.pool, author, "news", "editor").await;
    sqlx::query(sakka_db::sq(
        "UPDATE spaces SET git_remote = $1 WHERE slug = $2",
    ))
    .bind("fixture")
    .bind("news")
    .execute(&state.pool)
    .await
    .unwrap();

    // Git cannot track an empty directory. Leave a pending file in the space
    // mirror so the category submission can be identified by its message.
    let path = "news/general/pending.typ";
    let pending = tmp.path().join(".repos/fixture").join(path);
    std::fs::create_dir_all(pending.parent().unwrap()).unwrap();
    std::fs::write(&pending, "Pending").unwrap();

    let request = post_request(
        "/spaces/news/categories",
        Some(&session),
        json!({"name":"Local"}),
    );
    let (next, body) = saved_with_next_writer(&state, request).await;
    assert_eq!(body["slug"], "local");
    assert!(tmp.path().join("content/news/local").is_dir());
    assert!(sakka_git::codename_head_oid(tmp.path(), "fixture").is_none());
    drop(next);

    // A root request flushes the same queue without adding a space commit.
    timeout(HANG_LIMIT, state.commit_queue.commit("Drain queue".into()))
        .await
        .unwrap();
    let history = sakka_git::codename_file_history(tmp.path(), "fixture", path, 1).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].message, "Create category news/local");
}

#[tokio::test]
async fn move_records_destination_history_before_the_next_writer() {
    let (tmp, state, author, session) = operator().await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    grant_space_role(&state.pool, author, "news", "editor").await;
    for (category, slug) in [("general", "item"), ("local", "other")] {
        crate::api::rbac_http_test::seed_post_with_file(
            &state.pool,
            tmp.path(),
            "news",
            category,
            slug,
            author,
            false,
            "public",
        )
        .await;
    }
    sqlx::query("UPDATE spaces SET git_remote = 'fixture' WHERE slug = 'news'")
        .execute(&state.pool)
        .await
        .unwrap();
    let source = "content/news/general/item.typ";
    let previous = sakka_git::commit_to_codename(tmp.path(), "fixture", &[source], "Seed post")
        .unwrap()
        .unwrap()
        .to_string();

    let request = post_request(
        "/spaces/news/general/posts/item/move",
        Some(&session),
        json!({"target_space":"news", "target_category":"local"}),
    );
    let (next, _) = saved_with_next_writer(&state, request).await;
    let head = sakka_git::codename_head_oid(tmp.path(), "fixture").unwrap();
    assert_ne!(head, previous);
    assert_eq!(
        sakka_db::posts::history_start_oid(&state.pool, "news", "local", "item")
            .await
            .unwrap(),
        Some(head.clone())
    );
    let destination = "news/local/item.typ";
    assert_eq!(
        sakka_git::codename_file_at_version(tmp.path(), "fixture", &head, destination).unwrap(),
        Some(std::fs::read_to_string(tmp.path().join("content").join(destination)).unwrap())
    );
    drop(next);
    timeout(HANG_LIMIT, state.commit_queue.commit("Drain queue".into()))
        .await
        .unwrap();
    let final_head = sakka_git::codename_head_oid(tmp.path(), "fixture").unwrap();
    assert!(
        sakka_git::codename_file_at_version(
            tmp.path(),
            "fixture",
            &final_head,
            "news/general/item.typ"
        )
        .unwrap()
        .is_none()
    );
}
