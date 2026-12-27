//! Space privacy must also protect legacy files without private media metadata.

use super::*;

async fn fixture(
    indexed: bool,
) -> (
    TempDir,
    Arc<AppState>,
    crate::api::auth::AuthUser,
    crate::api::auth::AuthUser,
) {
    let project = TempDir::new().unwrap();
    let state = crate::api::posts::tests::make_state(project.path()).await;
    for space in ["secret", "public"] {
        crate::api::posts::tests::create_public_space_in_db(&state.pool, space).await;
    }
    let mut users = Vec::new();
    for name in ["member", "outsider"] {
        let id = sakka_db::users::create(&state.pool, name, "unused", sakka_db::users::Role::User)
            .await
            .unwrap();
        sakka_db::sessions::create(&state.pool, name, id, 3600)
            .await
            .unwrap();
        users.push(crate::api::auth::AuthUser {
            id,
            username: name.into(),
            role: "user".into(),
        });
    }
    sakka_db::permissions::set(&state.pool, users[0].id, "secret", "reader")
        .await
        .unwrap();
    let root = project.path().join("media");
    for name in ["secret/hidden.pdf", "public/visible.pdf", "flat.pdf"] {
        let file = root.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, b"%PDF fixture").unwrap();
    }
    if indexed {
        sakka_db::media::upsert(
            &state.pool,
            &sakka_db::media::MediaRow {
                filename: "secret/hidden.pdf".into(),
                content_type: "application/pdf".into(),
                size: 12,
                sha256: "fixture".into(),
                uploaded_at: 1,
                uploaded_by: Some(users[0].id),
                backend: "local".into(),
                is_private: false,
                probe_json: None,
            },
        )
        .await
        .unwrap();
    }
    // Media existed while this space was public; no per-file flag is changed.
    sqlx::query(sakka_db::sq(
        "UPDATE spaces SET visibility='private' WHERE slug='secret'",
    ))
    .execute(&state.pool)
    .await
    .unwrap();
    (project, state, users.remove(0), users.remove(0))
}

async fn read(state: Arc<AppState>, name: &str, session: Option<&str>) -> axum::response::Response {
    let mut request = anon_request();
    if let Some(session) = session {
        request.headers_mut().insert(
            header::COOKIE,
            HeaderValue::from_str(&format!("sakka_session={session}")).unwrap(),
        );
    }
    serve_media(
        axum::extract::State(state),
        axum::extract::Path(name.into()),
        request,
    )
    .await
    .into_response()
}

#[tokio::test]
async fn scoped_legacy_private_space_denies_anonymous_reader() {
    let (_project, state, _, _) = fixture(false).await;
    assert_eq!(
        read(state, "secret/hidden.pdf", None).await.status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn scoped_legacy_missing_space_denies_anonymous_reader() {
    let (project, state, _, _) = fixture(false).await;
    let orphan = project.path().join("media/orphan/flag.txt");
    std::fs::create_dir_all(orphan.parent().unwrap()).unwrap();
    std::fs::write(orphan, b"private flag").unwrap();

    assert_eq!(
        read(state, "orphan/flag.txt", None).await.status(),
        StatusCode::NOT_FOUND,
        "a file scoped to a missing space must not become public"
    );
}

#[tokio::test]
async fn scoped_legacy_missing_space_is_absent_from_media_listing() {
    let (project, state, _, outsider) = fixture(false).await;
    let orphan = project.path().join("media/orphan/flag.txt");
    std::fs::create_dir_all(orphan.parent().unwrap()).unwrap();
    std::fs::write(orphan, b"private flag").unwrap();

    let axum::Json(entries) =
        crate::api::media::list(axum::extract::State(state), axum::Extension(outsider))
            .await
            .unwrap();
    assert!(
        !entries.iter().any(|entry| entry.name == "orphan/flag.txt"),
        "media listing must not disclose files scoped to a missing space"
    );
}

#[tokio::test]
async fn scoped_legacy_private_space_denies_authenticated_outsider() {
    let (_project, state, _, _) = fixture(false).await;
    assert_eq!(
        read(state, "secret/hidden.pdf", Some("outsider"))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn scoped_legacy_private_space_member_gets_private_no_store() {
    let (_project, state, _, _) = fixture(false).await;
    let response = read(state, "secret/hidden.pdf", Some("member")).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("private, no-store")
    );
}

#[tokio::test]
async fn scoped_legacy_flat_and_public_files_remain_available() {
    let (_project, state, _, _) = fixture(false).await;
    for name in ["flat.pdf", "public/visible.pdf"] {
        assert_eq!(
            read(state.clone(), name, None).await.status(),
            StatusCode::OK
        );
    }
}

#[tokio::test]
async fn scoped_legacy_indexed_public_file_obeys_later_space_privacy() {
    let (_project, state, _, _) = fixture(true).await;
    assert_eq!(
        read(state.clone(), "secret/hidden.pdf", None)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    let response = read(state, "secret/hidden.pdf", Some("member")).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("private, no-store")
    );
}

#[tokio::test]
async fn scoped_legacy_listing_hides_private_space_names_from_outsider() {
    let (_project, state, member, outsider) = fixture(false).await;
    let axum::Json(entries) = crate::api::media::list(
        axum::extract::State(state.clone()),
        axum::Extension(outsider),
    )
    .await
    .unwrap();
    let names: Vec<_> = entries.into_iter().map(|entry| entry.name).collect();
    assert!(
        !names.contains(&"secret/hidden.pdf".into()),
        "private-space filename leaked through legacy listing"
    );
    assert!(names.contains(&"flat.pdf".into()));
    assert!(names.contains(&"public/visible.pdf".into()));
    let axum::Json(entries) =
        crate::api::media::list(axum::extract::State(state), axum::Extension(member))
            .await
            .unwrap();
    assert!(
        entries
            .iter()
            .any(|entry| entry.name == "secret/hidden.pdf")
    );
}

#[tokio::test]
async fn scoped_legacy_space_listing_uses_effective_privacy_for_external_urls() {
    let (project, state, member, _) = fixture(true).await;
    std::fs::write(project.path().join("sakka.toml"),
        "title='Test'\nbase_url='http://localhost'\n[media.backends.ghost]\ntype='s3'\npublic_url='https://cdn.example.test'\n").unwrap();
    sqlx::query(sakka_db::sq(
        "UPDATE media SET backend='ghost' WHERE filename='secret/hidden.pdf'",
    ))
    .execute(&state.pool)
    .await
    .unwrap();
    let axum::Json(entries) = crate::api::media::list_for_space(
        axum::extract::State(state),
        axum::Extension(member),
        axum::extract::Path("secret".into()),
        axum::extract::Query(Default::default()),
    )
    .await
    .unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].url, "/media/secret/hidden.pdf",
        "private-space media must not receive an unsigned public bucket URL"
    );
    assert!(entries[0].is_private);
}
