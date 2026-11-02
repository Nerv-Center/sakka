//! Restoring source cannot outrun its durable content and access records.
use super::*;
use crate::api::rbac_http_test::{
    create_test_user, grant_space_role, make_state, seed_post_with_file, seed_space,
};
use sakka_db::investigations::{ContentReference, NewGrant};

fn session_headers(session: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(
        "cookie",
        format!("sakka_session={session}").parse().unwrap(),
    );
    headers
}

/// Restore backs up the current source without holding the runtime thread.
#[cfg(unix)]
#[tokio::test]
async fn restore_backs_up_the_source_off_the_runtime_thread() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "held-restore", "public").await;
    let (actor, session) =
        create_test_user(&state.pool, "restorer", sakka_db::users::Role::Admin).await;
    grant_space_role(&state.pool, actor, "held-restore", "author").await;
    seed_post_with_file(
        &state.pool,
        tmp.path(),
        "held-restore",
        "general",
        "held",
        actor,
        false,
        "public",
    )
    .await;
    let path = tmp.path().join("content/held-restore/general/held.typ");
    let current = std::fs::read_to_string(&path).unwrap();
    std::fs::write(
        &path,
        current.replace("title = \"held\"", "title = \"Earlier\""),
    )
    .unwrap();
    sqlx::query("UPDATE spaces SET git_remote='fixture' WHERE slug='held-restore'")
        .execute(&state.pool)
        .await
        .unwrap();
    let version = sakka_git::commit_to_codename(
        tmp.path(),
        "fixture",
        &["content/held-restore/general/held.typ"],
        "Earlier version",
    )
    .unwrap()
    .unwrap()
    .to_string();
    let request = restore(
        State(state.clone()),
        Extension(AuthUser {
            id: actor,
            username: "restorer".into(),
            role: "admin".into(),
        }),
        session_headers(&session),
        Json(RestoreRequest {
            space: "held-restore".into(),
            category: "general".into(),
            slug: "held".into(),
            version_id: version,
        }),
    );
    let restored = crate::test_fifo::assert_reads_off_runtime(&path, current.as_bytes(), request)
        .await
        .unwrap();
    assert!(restored.0.restored);
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("title = \"Earlier\"")
    );
}

/// Restore reads the earlier version from the space's mirror without holding
/// the runtime thread. libgit2 opens the mirror's config when it opens it.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn restore_reads_the_version_off_the_runtime_thread() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "held-version", "public").await;
    let (actor, session) =
        create_test_user(&state.pool, "restorer", sakka_db::users::Role::Admin).await;
    grant_space_role(&state.pool, actor, "held-version", "author").await;
    seed_post_with_file(
        &state.pool,
        tmp.path(),
        "held-version",
        "general",
        "held",
        actor,
        false,
        "public",
    )
    .await;
    let path = tmp.path().join("content/held-version/general/held.typ");
    let current = std::fs::read_to_string(&path).unwrap();
    std::fs::write(
        &path,
        current.replace("title = \"held\"", "title = \"Earlier\""),
    )
    .unwrap();
    sqlx::query("UPDATE spaces SET git_remote='fixture' WHERE slug='held-version'")
        .execute(&state.pool)
        .await
        .unwrap();
    let version = sakka_git::commit_to_codename(
        tmp.path(),
        "fixture",
        &["content/held-version/general/held.typ"],
        "Earlier version",
    )
    .unwrap()
    .unwrap()
    .to_string();
    std::fs::write(&path, &current).unwrap();
    let request = restore(
        State(state.clone()),
        Extension(AuthUser {
            id: actor,
            username: "restorer".into(),
            role: "admin".into(),
        }),
        session_headers(&session),
        Json(RestoreRequest {
            space: "held-version".into(),
            category: "general".into(),
            slug: "held".into(),
            version_id: version,
        }),
    );
    let config = tmp.path().join(".repos/fixture/.git/config");
    let restored = crate::test_fifo::assert_opens_off_runtime(&config, request)
        .await
        .unwrap();
    assert!(restored.0.restored);
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("title = \"Earlier\"")
    );
}

#[tokio::test]
async fn restore_audit_failure_preserves_source_and_reports_failure() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "vault", "private").await;
    let (actor, session) =
        create_test_user(&state.pool, "restorer", sakka_db::users::Role::Admin).await;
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
    sakka_db::test_support::reject_write(&state.pool, "investigation_events", "INSERT").await;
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
        session_headers(&session),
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
    sakka_db::test_support::allow_write(&state.pool, "investigation_events", "INSERT").await;
    let result = restore(
        State(state.clone()),
        Extension(auth),
        session_headers(&session),
        Json(payload()),
    )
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
async fn restoring_a_public_post_to_private_closes_old_public_output() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "blog", "public").await;
    let (actor, session) =
        create_test_user(&state.pool, "restorer", sakka_db::users::Role::Admin).await;
    grant_space_role(&state.pool, actor, "blog", "author").await;
    seed_post_with_file(
        &state.pool,
        tmp.path(),
        "blog",
        "general",
        "secret",
        actor,
        false,
        "public",
    )
    .await;
    let path = tmp.path().join("content/blog/general/secret.typ");
    let public_source = std::fs::read_to_string(&path).unwrap();
    std::fs::write(
        &path,
        public_source.replace("visibility = \"public\"", "visibility = \"private\""),
    )
    .unwrap();
    sqlx::query("UPDATE spaces SET git_remote='fixture' WHERE slug='blog'")
        .execute(&state.pool)
        .await
        .unwrap();
    let version = sakka_git::commit_to_codename(
        tmp.path(),
        "fixture",
        &["content/blog/general/secret.typ"],
        "Private version",
    )
    .unwrap()
    .unwrap()
    .to_string();
    std::fs::write(&path, public_source).unwrap();
    let revision = sakka_db::build_revision::read(&state.pool).await.unwrap();
    let mut published = sakka_db::build_revision::guard(&state.pool, revision)
        .await
        .unwrap();
    sakka_db::build_revision::mark_published_in(&mut published, revision)
        .await
        .unwrap();
    published.commit().await.unwrap();
    assert!(
        sakka_db::build_revision::public_pages_ready(&state.pool)
            .await
            .unwrap()
    );

    let _writer = crate::publication::BuildGeneration::begin(&state.output_dir).unwrap();
    let restored = restore(
        State(state.clone()),
        Extension(AuthUser {
            id: actor,
            username: "restorer".into(),
            role: "admin".into(),
        }),
        session_headers(&session),
        Json(RestoreRequest {
            space: "blog".into(),
            category: "general".into(),
            slug: "secret".into(),
            version_id: version,
        }),
    )
    .await
    .unwrap();
    assert!(restored.0.restored);
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("visibility = \"private\"")
    );
    assert!(
        !sakka_db::build_revision::public_pages_ready(&state.pool)
            .await
            .unwrap(),
        "restoring private source must close the old public generation"
    );
}

#[tokio::test]
async fn managed_git_restore_rejects_before_touching_external_unique_bytes() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, session) =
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
    let actor = sakka_db::test_support::writer(&state.pool, uid).await;
    let location = sakka_db::post_documents::PostLocation {
        space: "news".into(),
        category: "general".into(),
        slug: "original".into(),
    };
    let doc = sakka_db::post_documents::adopt_legacy_post(
        &state.pool,
        actor.grant(),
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
        AuthUser {
            id: uid,
            username: "managed-restorer".into(),
            role: "user".into(),
        },
        session_headers(&session),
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
        sakka_db::post_documents::get_document(&state.pool, &actor.reader(), &doc.post_id)
            .await
            .unwrap(),
        doc
    );
}
