//! Media storage keeps its claim protocol; follow-up source edits are recoverable.
use crate::api::mutation::endpoint_tests::operator;
use axum::http::StatusCode;
use tower::ServiceExt;

async fn fixture() -> (
    tempfile::TempDir,
    std::sync::Arc<crate::serve::AppState>,
    String,
) {
    let (tmp, state, id, session) = operator().await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "news", "public").await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, id, "news", "author").await;
    std::fs::create_dir_all(tmp.path().join("content/news/general")).unwrap();
    std::fs::write(
        tmp.path().join("content/news/general/reference.typ"),
        "#media(\"banner.png\")",
    )
    .unwrap();
    state
        .backend("local")
        .unwrap()
        .upload("banner.png", b"media bytes", "image/png")
        .await
        .unwrap();
    (tmp, state, session)
}

fn request(session: &str) -> axum::http::Request<axum::body::Body> {
    crate::api::rbac_http_test::post_request(
        "/admin/media/move",
        Some(session),
        serde_json::json!({"from":"banner.png","to":"news/banner.png"}),
    )
}

#[tokio::test]
async fn media_reference_write_waits_for_source_recovery() {
    let (tmp, state, session) = fixture().await;
    let (started, resume) = crate::api::auth::credential_race_tests::install(
        "media-reference-admission",
        &state.project_dir.to_string_lossy(),
    );
    let mut moving = tokio::spawn(crate::api::router(state.clone()).oneshot(request(&session)));
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    let gate = crate::mutation_store::recovery::acquire(tmp.path(), &state.pool)
        .await
        .unwrap();
    resume.send(()).unwrap();
    let premature = tokio::time::timeout(std::time::Duration::from_millis(150), &mut moving).await;
    drop(gate);
    let response = match premature {
        Ok(result) => {
            assert_eq!(result.unwrap().unwrap().status(), StatusCode::OK);
            panic!("media references were changed while recovery owned the project");
        }
        Err(_) => moving.await.unwrap().unwrap(),
    };
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("content/news/general/reference.typ")).unwrap(),
        "#media(\"news/banner.png\")"
    );
}

#[tokio::test]
async fn failed_reference_commit_restores_source_without_reversing_media_storage() {
    let (tmp, state, session) = fixture().await;
    crate::mutation_store::test_support::fail_file_commits(&state.pool).await;
    let response = crate::api::router(state.clone())
        .oneshot(request(&session))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        state
            .backend("local")
            .unwrap()
            .get("news/banner.png")
            .await
            .is_ok()
    );
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("content/news/general/reference.typ")).unwrap(),
        "#media(\"banner.png\")"
    );
}

#[tokio::test]
async fn reference_followup_rechecks_revoked_credentials() {
    let (tmp, state, session) = fixture().await;
    let (started, resume) = crate::api::auth::credential_race_tests::install(
        "media-reference-admission",
        &state.project_dir.to_string_lossy(),
    );
    let moving = tokio::spawn(crate::api::router(state.clone()).oneshot(request(&session)));
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    let logout = axum::http::Request::builder()
        .method("POST")
        .uri("/auth/logout")
        .header("cookie", format!("sakka_session={session}"))
        .body(axum::body::Body::empty())
        .unwrap();
    assert_eq!(
        crate::api::router(state)
            .oneshot(logout)
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    resume.send(()).unwrap();
    // The move committed before the logout; the reference rewrite after it
    // is refused, and the refusal is the response.
    assert_eq!(
        moving.await.unwrap().unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("content/news/general/reference.typ")).unwrap(),
        "#media(\"banner.png\")"
    );
}

#[tokio::test]
async fn media_reference_rewrite_skips_managed_sources_and_physical_aliases() {
    let (tmp, state, session) = fixture().await;
    let user = sakka_db::users::find_by_username(&state.pool, "mutation-operator")
        .await
        .unwrap()
        .unwrap();
    let hash = crate::api::auth::sha256_hex(&session);
    let document = sakka_content::content::source_envelope::SourceEnvelope::parse(
        "---\ntitle='Managed'\ndate='2026-11-11'\n---\n#media(\"banner.png\")".into(),
    )
    .unwrap()
    .draft();
    sakka_db::post_documents::create_document(
        &state.pool,
        sakka_db::grant_authority::GrantActor::Personal {
            user_id: user.id,
            presenting_hash: &hash,
        },
        sakka_db::post_documents::CreateDocumentRequest {
            mode: sakka_db::post_documents::SaveMode {
                kind: sakka_db::post_documents::SaveKind::Explicit,
                edit_session: None,
                schedule_version: None,
            },
            space: "news".into(),
            category: "general".into(),
            slug: Some("managed".into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document,
        },
    )
    .await
    .unwrap();
    let managed = tmp.path().join("content/news/general/managed.typ");
    std::fs::write(&managed, "#media(\"banner.png\")").unwrap();
    let alias = tmp.path().join("content/news/general/reference.typ");
    std::fs::remove_file(&alias).unwrap();
    std::fs::hard_link(&managed, &alias).unwrap();
    let response = crate::api::router(state)
        .oneshot(request(&session))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        std::fs::read_to_string(managed).unwrap(),
        "#media(\"banner.png\")"
    );
    assert_eq!(
        std::fs::read_to_string(alias).unwrap(),
        "#media(\"banner.png\")"
    );
}
