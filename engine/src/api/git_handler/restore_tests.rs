//! Restoring source cannot outrun its durable content and access records.
use super::*;
use crate::api::rbac_http_test::{
    create_test_user, grant_space_role, make_state, seed_post_with_file, seed_space,
};
use sakka_db::investigations::{ContentReference, NewGrant};

#[tokio::test]
async fn restore_audit_failure_preserves_source_and_reports_failure() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "vault", "private").await;
    let (actor, _) = create_test_user(&state.pool, "restorer", sakka_db::users::Role::Admin).await;
    grant_space_role(&state.pool, actor, "vault", "author").await;
    seed_post_with_file(
        &state.pool,
        tmp.path(),
        "vault",
        "general",
        "secret",
        actor,
        false,
        "public",
    )
    .await;
    let path = tmp.path().join("content/vault/general/secret.typ");
    let original = std::fs::read_to_string(&path).unwrap();
    sqlx::query("UPDATE spaces SET git_remote='fixture' WHERE slug='vault'")
        .execute(&state.pool)
        .await
        .unwrap();
    let version = sakka_git::commit_to_codename(
        tmp.path(),
        "fixture",
        &["content/vault/general/secret.typ"],
        "Fixture original",
    )
    .unwrap()
    .unwrap()
    .to_string();
    let latest = original.replace("title = \"secret\"", "title = \"Latest\"") + "\nLatest source\n";
    std::fs::write(&path, &latest).unwrap();
    sakka_git::commit_to_codename(
        tmp.path(),
        "fixture",
        &["content/vault/general/secret.typ"],
        "Fixture latest",
    )
    .unwrap();
    let (fm, _) = parse_frontmatter(&latest).unwrap();
    sakka_db::posts::upsert(
        &state.pool,
        &sakka_db::posts::row_from_fm("vault", "general", "secret", &fm, &path, Some(actor)),
    )
    .await
    .unwrap();
    let now = chrono::Utc::now().timestamp();
    let grant = sakka_db::investigations::create(
        &state.pool,
        NewGrant {
            actor_user_id: actor,
            actor_name: "restorer".into(),
            reference: ContentReference::Post {
                space: "vault".into(),
                category: "general".into(),
                slug: "secret".into(),
            },
            canonical_reference: "/vault/general/secret".into(),
            owner_space_key: None,
            identity: "fixture-current-source".into(),
            reason: "Reported private content review".into(),
            expires_at: now + 3600,
        },
        now,
    )
    .await
    .unwrap();
    sqlx::query("CREATE TRIGGER reject_event BEFORE INSERT ON investigation_events BEGIN SELECT RAISE(ABORT,'fixture audit failure'); END").execute(&state.pool).await.unwrap();
    let auth = AuthUser {
        id: actor,
        username: "restorer".into(),
        role: "admin".into(),
    };
    let payload = || RestoreRequest {
        space: "vault".into(),
        category: "general".into(),
        slug: "secret".into(),
        version_id: version.clone(),
    };
    let result = restore(
        State(state.clone()),
        Extension(auth.clone()),
        Json(payload()),
    )
    .await;
    assert!(
        result.is_err(),
        "restore must report a failed durable mutation"
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), latest);
    assert_eq!(
        std::fs::read_to_string(tmp.path().join(".repos/fixture/vault/general/secret.typ"))
            .unwrap(),
        latest
    );
    assert!(
        sakka_db::investigations::get(&state.pool, &grant.id)
            .await
            .unwrap()
            .unwrap()
            .ended_at
            .is_none()
    );
    sqlx::query("DROP TRIGGER reject_event")
        .execute(&state.pool)
        .await
        .unwrap();
    let result = restore(State(state.clone()), Extension(auth), Json(payload()))
        .await
        .unwrap();
    assert!(result.0.restored);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    assert_eq!(
        sakka_db::investigations::get(&state.pool, &grant.id)
            .await
            .unwrap()
            .unwrap()
            .end_reason
            .as_deref(),
        Some("changed")
    );
}

#[tokio::test]
async fn managed_git_restore_rejects_before_touching_external_unique_bytes() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, _) =
        create_test_user(&state.pool, "managed-restorer", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "news", "author").await;
    seed_post_with_file(
        &state.pool,
        tmp.path(),
        "news",
        "general",
        "original",
        uid,
        false,
        "public",
    )
    .await;
    let path = tmp.path().join("content/news/general/original.typ");
    let raw = std::fs::read_to_string(&path).unwrap();
    let oid = sakka_git::commit_to_codename(
        tmp.path(),
        "fixture",
        &["content/news/general/original.typ"],
        "Original fixture",
    )
    .unwrap()
    .unwrap()
    .to_string();
    let actor = sakka_db::post_documents::DocumentActor { user_id: uid };
    let location = sakka_db::post_documents::PostLocation {
        space: "news".into(),
        category: "general".into(),
        slug: "original".into(),
    };
    let doc = sakka_db::post_documents::adopt_legacy_post(
        &state.pool,
        &actor,
        &location,
        &raw,
        chrono::Utc::now(),
    )
    .await
    .unwrap();
    let unique = format!("{raw}\nUNIQUE external source");
    std::fs::write(&path, &unique).unwrap();
    let result = restore_source::restore_snapshot(
        state.clone(),
        RestoreRequest {
            space: "news".into(),
            category: "general".into(),
            slug: "original".into(),
            version_id: oid,
        },
        Some("fixture".into()),
        "content/news/general/original.typ".into(),
    )
    .await;
    assert_eq!(result.unwrap_err().0, axum::http::StatusCode::CONFLICT);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), unique);
    assert_eq!(
        std::fs::read_to_string(tmp.path().join(".repos/fixture/news/general/original.typ"))
            .unwrap(),
        raw
    );
    assert_eq!(
        sakka_db::post_documents::get_document(&state.pool, &actor, &doc.post_id)
            .await
            .unwrap(),
        doc
    );
}
