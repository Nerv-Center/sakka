//! Space administrators see ended records, with no active records or totals.
use super::*;

async fn activity(f: &Fixture, path: &str) -> serde_json::Value {
    let (status, _, body) = f
        .send(Some(&f.member), "GET", path, serde_json::json!({}))
        .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert!(!String::from_utf8_lossy(&body).contains("Test content."));
    serde_json::from_slice(&body).unwrap()
}

#[tokio::test]
async fn activity_is_absent_until_revoke_then_keeps_views_and_deleted_actor_name() {
    let f = Fixture::new().await;
    let grant = f.grant("/blogs/vault/general/secret/").await;
    let id = grant["id"].as_str().unwrap();
    let active = activity(&f, "/spaces/vault/investigations").await;
    assert_eq!(active["grants"], serde_json::json!([]));
    assert!(active.get("total").is_none());
    assert!(!active.to_string().contains("investigator"));
    let (status, _, _) = f
        .send(
            Some(&f.token),
            "GET",
            &format!("/admin/investigations/{id}/content"),
            serde_json::json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        f.send(
            Some(&f.other),
            "POST",
            &format!("/admin/investigations/{id}/end"),
            serde_json::json!({})
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    sakka_db::users::delete(&f.state.pool, f.admin)
        .await
        .unwrap();
    let ended = activity(&f, "/spaces/vault/investigations").await;
    assert_eq!(ended["grants"].as_array().unwrap().len(), 1);
    let row = &ended["grants"][0];
    assert_eq!(row["actor_user_id"], serde_json::Value::Null);
    assert_eq!(row["actor_name"], "investigator");
    assert_eq!(row["reason"], grant["reason"]);
    assert_eq!(row["views"], 1);
    assert_eq!(row["status"], "revoked");
}

#[tokio::test]
async fn expiry_is_visible_without_cleanup_and_active_rows_do_not_consume_pages() {
    let f = Fixture::new().await;
    let old = f.grant("/blogs/vault/general/secret/").await;
    let now = sakka_content::dates::now_seconds();
    sqlx::query(sakka_db::sq(
        "UPDATE investigation_grants SET created_at=$1,expires_at=$2 WHERE id=$3",
    ))
    .bind(now - 3601)
    .bind(now - 1)
    .bind(old["id"].as_str().unwrap())
    .execute(&f.state.pool)
    .await
    .unwrap();
    let active = f.grant("/blogs/vault/general/secret/").await;
    let first = activity(&f, "/spaces/vault/investigations?limit=1").await;
    assert_eq!(first["grants"].as_array().unwrap().len(), 1);
    assert_eq!(first["grants"][0]["id"], old["id"]);
    assert_eq!(first["grants"][0]["ended_at"], now - 1);
    assert_eq!(first["grants"][0]["status"], "expired");
    assert!(!first.to_string().contains(active["id"].as_str().unwrap()));
    assert_eq!(
        activity(&f, "/spaces/vault/investigations?limit=1&offset=1").await["grants"],
        serde_json::json!([])
    );
}

#[tokio::test]
async fn content_changes_disclose_the_record_but_outsiders_cannot_read_activity() {
    let f = Fixture::new().await;
    let grant = f.grant("/blogs/vault/general/secret/").await;
    sqlx::query("UPDATE posts SET title='Changed' WHERE slug='secret'")
        .execute(&f.state.pool)
        .await
        .unwrap();
    let changed = activity(&f, "/spaces/vault/investigations").await;
    assert_eq!(changed["grants"][0]["status"], "changed");
    assert_eq!(changed["grants"][0]["id"], grant["id"]);
    assert_eq!(
        f.send(
            Some(&f.token),
            "GET",
            "/spaces/vault/investigations",
            serde_json::json!({})
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        f.send(
            Some(&f.member),
            "GET",
            "/admin/audit",
            serde_json::json!({})
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    seed_space(&f.state.pool, f._directory.path(), "other-space", "private").await;
    assert_eq!(
        f.send(
            Some(&f.member),
            "GET",
            "/spaces/other-space/investigations",
            serde_json::json!({})
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    sqlx::query("UPDATE spaces SET visibility='public' WHERE slug='vault'")
        .execute(&f.state.pool)
        .await
        .unwrap();
    assert_eq!(
        f.send(
            Some(&f.token),
            "GET",
            "/spaces/vault/investigations",
            serde_json::json!({})
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn a_replacement_space_cannot_read_the_previous_spaces_investigations() {
    let f = Fixture::new().await;
    let _ = f.grant("/blogs/vault/general/secret/").await;
    let owner = sakka_db::users::find_by_username(&f.state.pool, "space-owner")
        .await
        .unwrap()
        .unwrap()
        .id;
    sakka_db::spaces::delete(&f.state.pool, "vault")
        .await
        .unwrap();
    seed_space(&f.state.pool, f._directory.path(), "vault", "private").await;
    sakka_db::permissions::set(&f.state.pool, owner, "vault", "space-admin")
        .await
        .unwrap();
    assert_eq!(
        activity(&f, "/spaces/vault/investigations").await["grants"],
        serde_json::json!([])
    );
}
