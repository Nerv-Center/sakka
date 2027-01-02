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
    // Keep the FIFO available for the mirror commit queued by the restore.
    let commits = state.commit_queue.clone();
    let restored = crate::test_fifo::assert_opens_off_runtime(&config, async move {
        let result = request.await;
        commits.commit("Drain Git queue".into()).await;
        result
    })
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
    let now = sakka_content::dates::now_seconds();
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

/// Restore a private version over a public post, which `blocked` keeps off the
/// site, and return whether the public pages are still served.
async fn public_pages_after_restoring_a_private_version(blocked: bool) -> bool {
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
    let public_source = std::fs::read_to_string(&path).unwrap().replace(
        "visibility = ",
        "publish_at = \"2020-01-01T00:00:00Z\"\nvisibility = ",
    );
    std::fs::write(
        &path,
        public_source.replace("visibility = \"public\"", "visibility = \"private\""),
    )
    .unwrap();
    sqlx::query("UPDATE spaces SET git_remote='fixture' WHERE slug='blog'")
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query(sakka_db::sq(
        "UPDATE posts SET publish_at='2020-01-01T00:00:00Z', access_lost_at=$1 WHERE slug='secret'",
    ))
    .bind(blocked.then_some(0_i64))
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
    sakka_db::build_revision::public_pages_ready(&state.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn restoring_a_public_post_to_private_closes_old_public_output() {
    assert!(
        !public_pages_after_restoring_a_private_version(false).await,
        "restoring private source must close the old public generation"
    );
}

#[tokio::test]
async fn restoring_a_blocked_post_to_private_keeps_the_public_output() {
    assert!(public_pages_after_restoring_a_private_version(true).await);
}

#[tokio::test]
async fn git_restore_of_a_recorded_post_publishes_the_old_text() {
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
    let doc = sakka_db::test_support::post_from_file(&state.pool, actor.grant(), &location, &raw)
        .await
        .unwrap();
    let unique = format!("{raw}\nUNIQUE external source");
    std::fs::write(&path, &unique).unwrap();
    assert!(matches!(
        sakka_db::post_documents::record_file_edit(&state.pool, &location, &unique, None)
            .await
            .unwrap(),
        sakka_db::post_documents::FileEditOutcome::Recorded { .. }
    ));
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
    assert!(result.is_ok(), "restore must succeed, got {result:?}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), raw);
    assert_eq!(
        std::fs::read_to_string(tmp.path().join(".repos/fixture/news/general/original.typ"))
            .unwrap(),
        raw
    );
    let head = sakka_db::post_documents::get_document(&state.pool, &actor.reader(), &doc.post_id)
        .await
        .unwrap();
    let live: (String, String, Option<i64>) = sqlx::query_as(
        "SELECT raw_post,origin,published_by FROM post_document_versions WHERE post_id=$1 AND version=$2",
    )
    .bind(&doc.post_id)
    .bind(head.live_version.unwrap())
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(live, (raw, "file".into(), Some(uid)));
    let newest: i64 =
        sqlx::query_scalar("SELECT MAX(version) FROM post_document_versions WHERE post_id=$1")
            .bind(&doc.post_id)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(head.live_version, Some(newest));
}

/// The version that waits for its build would replace what was restored.
#[tokio::test]
async fn git_restore_of_a_post_that_is_being_published_writes_no_file() {
    restore_while_a_newer_version_waits(false).await;
}

/// The answer would say that readers get that text, and the build then publishes
/// the newer version.
#[tokio::test]
async fn git_restore_to_the_live_text_is_refused_while_a_newer_version_waits() {
    restore_while_a_newer_version_waits(true).await;
}

async fn restore_while_a_newer_version_waits(to_live_text: bool) {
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
    let doc = sakka_db::test_support::post_from_file(&state.pool, actor.grant(), &location, &raw)
        .await
        .unwrap();
    let _writer = crate::publication::BuildGeneration::begin(&state.output_dir).unwrap();
    let edited = if to_live_text {
        raw.clone()
    } else {
        raw.replace("title = \"original\"", "title = \"On disk\"")
    };
    assert_eq!(edited == raw, to_live_text);
    sakka_db::post_documents::record_file_edit(&state.pool, &location, &edited, None)
        .await
        .unwrap();
    let head = sakka_db::post_documents::get_document(&state.pool, &actor.reader(), &doc.post_id)
        .await
        .unwrap();
    let mut next = head.document.clone();
    next.metadata.title = "Newer".into();
    let head = sakka_db::post_documents::save_document(
        &state.pool,
        actor.grant(),
        &doc.post_id,
        &head.draft_revision,
        next,
        None,
    )
    .await
    .unwrap();
    sakka_db::publications::posts::enqueue_post(
        &state.pool,
        actor.grant(),
        &doc.post_id,
        &head.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let mirror = tmp.path().join(".repos/fixture/news/general/original.typ");
    for file in [&path, &mirror] {
        std::fs::write(file, &edited).unwrap();
    }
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
    let error = result.unwrap_err();
    assert_eq!(error.status(), axum::http::StatusCode::CONFLICT);
    assert_eq!(
        error.1,
        "This post is being published. Try again in a moment."
    );
    for file in [&path, &mirror] {
        assert_eq!(std::fs::read_to_string(file).unwrap(), edited);
    }
}

#[tokio::test]
async fn git_restore_at_an_address_held_by_a_draft_only_record_is_refused() {
    use sakka_content::content::source_envelope::SourceEnvelope;
    use sakka_db::post_documents::{self, CreateDocumentRequest};
    let tmp = tempfile::TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, session) = create_test_user(
        &state.pool,
        "reservation-restorer",
        sakka_db::users::Role::User,
    )
    .await;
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
    let doc = post_documents::create_document(
        &state.pool,
        actor.grant(),
        CreateDocumentRequest {
            mode: post_documents::SaveMode::default(),
            space: "news".into(),
            category: "general".into(),
            slug: Some("elsewhere".into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document: SourceEnvelope::parse(raw.clone()).unwrap().draft(),
        },
    )
    .await
    .unwrap();
    assert_eq!(doc.live_version, None);
    sqlx::query(
        "INSERT INTO post_route_reservations(space,category,slug,post_id,category_key,slug_key) VALUES('news','general','original',$1,'general','original')",
    )
    .bind(&doc.post_id).execute(&state.pool).await.unwrap();
    let unique = format!("{raw}\nUNIQUE external source");
    std::fs::write(&path, &unique).unwrap();
    let result = restore_source::restore_snapshot(
        state.clone(),
        AuthUser {
            id: uid,
            username: "reservation-restorer".into(),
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
    let error = result.unwrap_err();
    assert_eq!(error.0, axum::http::StatusCode::CONFLICT);
    assert_eq!(error.1, "Managed post requires the document editor");
    assert_eq!(std::fs::read_to_string(path).unwrap(), unique);
    assert_eq!(
        std::fs::read_to_string(tmp.path().join(".repos/fixture/news/general/original.typ"))
            .unwrap(),
        raw,
    );
    assert_eq!(
        post_documents::get_document(&state.pool, &actor.reader(), &doc.post_id)
            .await
            .unwrap(),
        doc
    );
}

/// A version that brings another publication time names who restored it as the
/// account that set the time. One with the same time does so only when the post
/// is a draft, and a draft version names nobody.
#[tokio::test]
async fn a_restored_time_names_the_account_that_restored_it() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "timed", "public").await;
    let (actor, session) =
        create_test_user(&state.pool, "restorer", sakka_db::users::Role::Admin).await;
    grant_space_role(&state.pool, actor, "timed", "author").await;
    seed_post_with_file(
        &state.pool,
        tmp.path(),
        "timed",
        "general",
        "held",
        actor,
        false,
        "public",
    )
    .await;
    let path = tmp.path().join("content/timed/general/held.typ");
    let current = std::fs::read_to_string(&path).unwrap();
    std::fs::write(
        &path,
        current.replace(
            "title = \"held\"",
            "publish_at = \"2099-01-01T00:00:00Z\"\ntitle = \"held\"",
        ),
    )
    .unwrap();
    sqlx::query("UPDATE spaces SET git_remote='fixture' WHERE slug='timed'")
        .execute(&state.pool)
        .await
        .unwrap();
    let scheduled = std::fs::read_to_string(&path).unwrap();
    let draft = scheduled.replace("draft = false", "draft = true");
    assert_ne!(draft, scheduled);
    let mut versions = Vec::new();
    for source in [&draft, &scheduled] {
        std::fs::write(&path, source).unwrap();
        let version = sakka_git::commit_to_codename(
            tmp.path(),
            "fixture",
            &["content/timed/general/held.typ"],
            "Scheduled version",
        );
        versions.push(version.unwrap().unwrap().to_string());
    }
    std::fs::write(&path, &current).unwrap();
    let mut accounts = Vec::new();
    for version in [1, 1, 0, 1] {
        let _ = restore(
            State(state.clone()),
            Extension(AuthUser {
                id: actor,
                username: "restorer".into(),
                role: "admin".into(),
            }),
            session_headers(&session),
            Json(RestoreRequest {
                space: "timed".into(),
                category: "general".into(),
                slug: "held".into(),
                version_id: versions[version].clone(),
            }),
        )
        .await
        .unwrap();
        let account: Option<i64> =
            sqlx::query_scalar("SELECT scheduled_by FROM posts WHERE slug='held'")
                .fetch_one(&state.pool)
                .await
                .unwrap();
        accounts.push(account);
        sqlx::query("UPDATE posts SET scheduled_by=NULL")
            .execute(&state.pool)
            .await
            .unwrap();
    }
    assert_eq!(accounts, [Some(actor), None, None, Some(actor)]);
}
