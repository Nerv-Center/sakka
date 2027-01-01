use axum::{body::to_bytes, http::StatusCode};
use sakka_db::logs::{AT_PER_SECOND, LogCategory, LogKey, LogOrder, RowKey};
use sakka_db::media::MediaRow;
use sakka_db::users::Role;
use serde_json::{Value, json};
use tower::ServiceExt;

use super::{get, setup, visible_encode_job};
use crate::api::logs_handler::token::{
    ListToken, decode_list, encode_cursor, encode_list, params_hash,
};
use crate::api::rbac_http_test::{create_test_user, get_request, seed_post_with_file, seed_space};

fn files(body: &Value) -> Vec<&str> {
    body["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["encode"]["media_filename"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn encode_jobs_on_unreadable_files_stay_out_of_entries_total_and_totals() {
    let f = setup().await;
    let pool = &f.state.pool;
    let now = sakka_content::dates::now_seconds();
    visible_encode_job(&f, "blog/open-mk-77.png", "done", now - 20, Some(now - 10)).await;
    seed_space(pool, f.tmp.path(), "vault", "private").await;
    visible_encode_job(
        &f,
        "vault/clip-mk-77.png",
        "failed",
        now - 20,
        Some(now - 5),
    )
    .await;
    let (member_id, member_token) = create_test_user(pool, "logs-member", Role::Admin).await;
    sakka_db::permissions::set(pool, member_id, "vault", "space-admin")
        .await
        .unwrap();

    // The hidden newest job fills the first SQL batch.
    let query = "q=mk-77&category=encode&totals=1&limit=1";
    let (status, outsider) = get(&f.app, &f.admin.1, query).await;
    assert_eq!(status, StatusCode::OK, "{outsider}");
    assert_eq!(files(&outsider), ["blog/open-mk-77.png"]);
    assert_eq!(outsider["total"], json!(1));
    assert_eq!(outsider["totals"]["encode"], json!(1));

    let (status, member) = get(&f.app, &member_token, query).await;
    assert_eq!(status, StatusCode::OK, "{member}");
    assert_eq!(files(&member), ["vault/clip-mk-77.png"]);
    assert_eq!(member["total"], json!(2));
    assert_eq!(member["totals"]["encode"], json!(2));
}

#[tokio::test]
async fn encode_logs_apply_the_queues_private_media_rules() {
    let f = setup().await;
    let pool = &f.state.pool;
    let (writer_id, writer_token) = create_test_user(pool, "logs-writer", Role::Admin).await;
    seed_space(pool, f.tmp.path(), "blog", "public").await;
    sakka_db::permissions::set(pool, writer_id, "blog", "author")
        .await
        .unwrap();
    sakka_db::permissions::set(pool, f.admin.0, "blog", "reader")
        .await
        .unwrap();
    let now = sakka_content::dates::now_seconds();
    for (filename, owner) in [
        ("blog/private-mk-77.png", f.admin.0),
        ("writer-mk-77.png", writer_id),
        ("reader-mk-77.png", f.admin.0),
    ] {
        sakka_db::media::upsert(
            pool,
            &MediaRow {
                filename: filename.into(),
                content_type: "image/png".into(),
                size: 42,
                sha256: filename.into(),
                uploaded_at: now - 20,
                uploaded_by: Some(owner),
                backend: "local".into(),
                is_private: true,
                probe_json: None,
            },
        )
        .await
        .unwrap();
        sakka_db::test_support::logs::encode_job(
            pool,
            filename,
            "avif",
            "done",
            now - 20,
            Some(now - 10),
            None,
        )
        .await;
    }

    for (token, expected) in [
        (&f.admin.1, &["reader-mk-77.png"][..]),
        (
            &writer_token,
            &["blog/private-mk-77.png", "writer-mk-77.png"][..],
        ),
    ] {
        let response = f
            .app
            .clone()
            .oneshot(get_request("/admin/baitai/jobs", Some(token)))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        let queue: Value = serde_json::from_slice(&bytes).unwrap();
        let mut queued_files: Vec<_> = queue["jobs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|job| job["media_filename"].as_str().unwrap())
            .collect();
        queued_files.sort_unstable();
        assert_eq!(queued_files.as_slice(), expected);

        let (status, logs) = get(&f.app, token, "category=encode&q=mk-77&totals=1").await;
        assert_eq!(status, StatusCode::OK, "{logs}");
        let mut logged_files = files(&logs);
        logged_files.sort_unstable();
        assert_eq!(logged_files, queued_files);
        assert_eq!(logs["total"], json!(expected.len()));
        assert_eq!(logs["totals"]["encode"], json!(expected.len()));
    }
}

#[tokio::test]
async fn a_forged_list_and_cursor_show_no_private_rows() {
    let f = setup().await;
    let pool = &f.state.pool;
    let (member, _) = create_test_user(pool, "logs-poster", Role::User).await;
    for (space, visibility, slug) in [("vault", "private", "secret"), ("blog", "public", "open")] {
        seed_space(pool, f.tmp.path(), space, visibility).await;
        seed_post_with_file(
            pool,
            f.tmp.path(),
            space,
            "general",
            slug,
            member,
            false,
            "public",
        )
        .await;
        sakka_db::audit::log(
            pool,
            Some(member),
            "post.update",
            Some("post"),
            Some(&format!("{space}/general/{slug}")),
            None,
            None,
        )
        .await
        .unwrap();
    }

    let list = encode_list(&ListToken {
        until_ms: sakka_content::dates::now().as_millisecond() + 59_000,
        audit_max_id: 9_000_000_000,
        skip: vec![],
    });
    let hash = params_hash(
        &list,
        1,
        Some(LogCategory::Audit),
        &[],
        None,
        LogOrder::Desc,
    );
    // The first cursor lies past the list's newest time and the second inside it.
    for second in [
        i64::MAX / AT_PER_SECOND,
        sakka_content::dates::now_seconds() + 30,
    ] {
        let cursor = encode_cursor(
            &LogKey {
                at: second * AT_PER_SECOND,
                category: LogCategory::Audit,
                row: RowKey::Id(i64::MAX),
            },
            &hash,
            &[],
        );
        let (status, body) = get(
            &f.app,
            &f.admin.1,
            &format!("category=audit&days=1&list={list}&cursor={cursor}"),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let entries = body["entries"].to_string();
        assert!(entries.contains("blog/general/open"), "{body}");
        assert!(!entries.contains("vault"), "{body}");
    }
}

#[tokio::test]
async fn the_list_does_not_tell_of_events_the_actor_cannot_see() {
    let f = setup().await;
    let now = sakka_content::dates::now_seconds();
    seed_space(&f.state.pool, f.tmp.path(), "vault", "private").await;
    let bound = async || {
        let body = f.ok("category=audit").await;
        let now = sakka_content::dates::now().as_millisecond();
        decode_list(body["list"].as_str().unwrap(), now)
            .unwrap()
            .audit_max_id
    };
    let visible = f.audit(now - 10).await;
    assert_eq!(bound().await, visible);
    sakka_db::audit::log(
        &f.state.pool,
        None,
        "post.update",
        Some("post"),
        Some("vault/general/secret"),
        None,
        None,
    )
    .await
    .unwrap();
    assert_eq!(bound().await, visible, "the list tells of a hidden event");
    let newer = f.audit(now - 5).await;
    assert_eq!(bound().await, newer);
}

#[tokio::test]
async fn encode_counts_apply_the_filters_only_to_the_list() {
    let f = setup().await;
    let now = sakka_content::dates::now_seconds();
    for (file, status, end) in [
        ("blog/one-mk-77.png", "failed", now - 10),
        ("blog/two-mk-77.png", "failed", now - 3 * 86_400),
        ("blog/three-mk-77.png", "done", now - 10),
        ("blog/other.png", "failed", now - 10),
    ] {
        visible_encode_job(&f, file, status, now - 4 * 86_400, Some(end)).await;
    }
    for (query, total) in [
        ("days=1&severity=error&q=mk-77.png", 1),
        ("days=7&severity=error&q=mk-77.png", 2),
        ("days=7&severity=warning", 0),
        ("days=7&q=DISK", 4),
    ] {
        let body = f.ok(&format!("category=encode&totals=1&{query}")).await;
        assert_eq!(body["total"], json!(total), "{query}: {body}");
        assert_eq!(body["totals"]["encode"], json!(4), "{query}: {body}");
    }
}

#[tokio::test]
async fn counting_encode_jobs_does_not_read_their_error_logs() {
    let f = setup().await;
    let now = sakka_content::dates::now_seconds();
    visible_encode_job(&f, "blog/mk-77.png", "failed", now - 20, Some(now - 10)).await;
    // A count that selects the whole job row fails without this column.
    sqlx::query("ALTER TABLE baitai_jobs RENAME COLUMN error_log TO error_log_away")
        .execute(&f.state.pool)
        .await
        .unwrap();
    let body = f.ok("category=audit&totals=1").await;
    assert_eq!(body["failed"], json!([]), "{body}");
    assert_eq!(body["totals"]["encode"], json!(1));
}
