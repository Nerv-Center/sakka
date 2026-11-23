//! Endpoint regressions for retained destinations and failed filesystem mutations.
use super::*;
use sakka_db::content_references::{self as references, ReferenceState};

async fn seeded(tmp: &TempDir) -> (Arc<AppState>, AuthUser) {
    let state = make_state(tmp.path()).await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('game','Game')")
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO categories(space,slug,name) VALUES('game','news','News')")
        .execute(&state.pool)
        .await
        .unwrap();
    let id = sakka_db::users::create(&state.pool, "admin", "test", sakka_db::users::Role::Admin)
        .await
        .unwrap();
    sakka_db::permissions::set(&state.pool, id, "game", "space-admin")
        .await
        .unwrap();
    create_post_on_disk(tmp.path(), "game", "news", "hello");
    create_post_in_db(&state.pool, "game", "news", "hello", id).await;
    references::backfill(&state.pool).await.unwrap();
    (
        state,
        AuthUser {
            id,
            username: "admin".into(),
            role: "admin".into(),
        },
    )
}

async fn current_headers(state: &Arc<AppState>, user: &AuthUser) -> HeaderMap {
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(&state.pool, &token, user.id, 3600)
        .await
        .unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(
        axum::http::header::COOKIE,
        format!("sakka_session={token}").parse().unwrap(),
    );
    headers
}

#[tokio::test]
async fn rename_endpoint_preserves_portable_destination() {
    let tmp = TempDir::new().unwrap();
    let (state, user) = seeded(&tmp).await;
    let old = references::owned(
        &state.pool,
        "post",
        "game",
        "news",
        "hello",
        ReferenceState::Active,
    )
    .await
    .unwrap()
    .unwrap();
    let _ = update(
        State(state.clone()),
        Extension(user),
        Path(("game".into(), "news".into(), "hello".into())),
        Json(UpdatePost {
            slug: Some("updated".into()),
            ..Default::default()
        }),
    )
    .await
    .unwrap();
    let new = references::owned(
        &state.pool,
        "post",
        "game",
        "news",
        "updated",
        ReferenceState::Active,
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(old.key, new.key);
    assert!(tmp.path().join("content/game/news/updated.typ").is_file());
    assert!(!tmp.path().join("content/game/news/hello.typ").exists());
}

#[tokio::test]
async fn rename_database_failure_keeps_old_source_and_reports_failure() {
    let tmp = TempDir::new().unwrap();
    let (state, user) = seeded(&tmp).await;
    let path = tmp.path().join("content/game/news/hello.typ");
    let raw = std::fs::read(&path).unwrap();
    for event in ["INSERT", "UPDATE", "DELETE"] {
        sakka_db::test_support::reject_write(&state.pool, "posts", event).await;
    }
    let result = update(
        State(state.clone()),
        Extension(user),
        Path(("game".into(), "news".into(), "hello".into())),
        Json(UpdatePost {
            slug: Some("updated".into()),
            title: Some("New title".into()),
            ..Default::default()
        }),
    )
    .await;
    assert_eq!(
        result
            .err()
            .expect("A failed database write must not report success")
            .0,
        axum::http::StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(std::fs::read(&path).unwrap(), raw);
    assert!(!tmp.path().join("content/game/news/updated.typ").exists());
    assert!(
        references::owned(
            &state.pool,
            "post",
            "game",
            "news",
            "hello",
            ReferenceState::Active
        )
        .await
        .unwrap()
        .is_some()
    );
}

#[tokio::test]
async fn category_database_failure_restores_directory() {
    let tmp = TempDir::new().unwrap();
    let (state, user) = seeded(&tmp).await;
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(&state.pool, &token, user.id, 3600)
        .await
        .unwrap();
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        axum::http::header::COOKIE,
        format!("sakka_session={token}").parse().unwrap(),
    );
    sakka_db::test_support::reject_write(&state.pool, "categories", "UPDATE").await;
    let payload = serde_json::from_value(serde_json::json!({"name":"Updates"})).unwrap();
    assert!(
        crate::api::categories::update(
            State(state),
            Extension(user),
            Path(("game".into(), "news".into())),
            headers,
            Json(payload)
        )
        .await
        .is_err()
    );
    assert!(tmp.path().join("content/game/news/hello.typ").is_file());
    assert!(!tmp.path().join("content/game/updates").exists());
}

#[tokio::test]
async fn move_endpoint_retains_the_selected_destination() {
    let tmp = TempDir::new().unwrap();
    let (state, user) = seeded(&tmp).await;
    sqlx::query("INSERT INTO categories(space,slug,name) VALUES('game','extra','Extra')")
        .execute(&state.pool)
        .await
        .unwrap();
    std::fs::create_dir_all(tmp.path().join("content/game/extra")).unwrap();
    let before = references::owned(
        &state.pool,
        "post",
        "game",
        "news",
        "hello",
        ReferenceState::Active,
    )
    .await
    .unwrap()
    .unwrap();
    let headers = current_headers(&state, &user).await;
    let _ = move_post(
        State(state.clone()),
        Extension(user),
        Path(("game".into(), "news".into(), "hello".into())),
        headers,
        Json(
            serde_json::from_value(
                serde_json::json!({"target_space":"game","target_category":"extra"}),
            )
            .unwrap(),
        ),
    )
    .await
    .unwrap();
    let after = references::owned(
        &state.pool,
        "post",
        "game",
        "extra",
        "hello",
        ReferenceState::Active,
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(before.key, after.key);
}

#[tokio::test]
async fn trash_and_restore_endpoints_retain_the_selected_destination() {
    let tmp = TempDir::new().unwrap();
    let (state, user) = seeded(&tmp).await;
    let before = references::owned(
        &state.pool,
        "post",
        "game",
        "news",
        "hello",
        ReferenceState::Active,
    )
    .await
    .unwrap()
    .unwrap();
    let headers = current_headers(&state, &user).await;
    let _ = delete(
        State(state.clone()),
        Extension(user.clone()),
        Path(("game".into(), "news".into(), "hello".into())),
        headers.clone(),
    )
    .await
    .unwrap();
    assert_eq!(
        references::find(&state.pool, &before.key)
            .await
            .unwrap()
            .unwrap()
            .state,
        1
    );
    let _ = crate::api::trash::restore(
        State(state.clone()),
        crate::api::write_authority::WriteAuthority::for_test_headers(
            user,
            &headers,
            crate::api::policy::AuthLevel::Admin,
            Some("game"),
        ),
        Path(("game".into(), "news".into(), "hello".into())),
    )
    .await
    .unwrap();
    assert_eq!(
        references::owned(
            &state.pool,
            "post",
            "game",
            "news",
            "hello",
            ReferenceState::Active
        )
        .await
        .unwrap()
        .unwrap()
        .key,
        before.key
    );
}

#[tokio::test]
async fn deleting_category_moves_only_selected_posts_to_the_chosen_target() {
    let tmp = TempDir::new().unwrap();
    let (state, user) = seeded(&tmp).await;
    sqlx::query("INSERT INTO categories(space,slug,name) VALUES('game','extra','Extra')")
        .execute(&state.pool)
        .await
        .unwrap();
    std::fs::create_dir_all(tmp.path().join("content/game/extra")).unwrap();
    create_post_on_disk(tmp.path(), "game", "news", "remaining");
    create_post_in_db(&state.pool, "game", "news", "remaining", user.id).await;
    let first = references::owned(
        &state.pool,
        "post",
        "game",
        "news",
        "hello",
        ReferenceState::Active,
    )
    .await
    .unwrap()
    .unwrap();
    let second = references::owned(
        &state.pool,
        "post",
        "game",
        "news",
        "remaining",
        ReferenceState::Active,
    )
    .await
    .unwrap()
    .unwrap();
    let payload = serde_json::from_value(
        serde_json::json!({"selected_posts":["hello"],"target_category":"extra"}),
    )
    .unwrap();
    let headers = current_headers(&state, &user).await;
    let _ = crate::api::categories::delete(
        State(state.clone()),
        Extension(user),
        Path(("game".into(), "news".into())),
        headers,
        Json(payload),
    )
    .await
    .unwrap();
    assert_eq!(
        references::find(&state.pool, &first.key)
            .await
            .unwrap()
            .unwrap()
            .category,
        "extra"
    );
    assert_eq!(
        references::find(&state.pool, &second.key)
            .await
            .unwrap()
            .unwrap()
            .category,
        "general"
    );
    assert!(tmp.path().join("content/game/extra/hello.typ").is_file());
    assert!(
        tmp.path()
            .join("content/game/general/remaining.typ")
            .is_file()
    );
}

#[tokio::test]
async fn purge_does_not_leave_a_reusable_trashed_identity() {
    let tmp = TempDir::new().unwrap();
    let (state, user) = seeded(&tmp).await;
    let first = references::owned(
        &state.pool,
        "post",
        "game",
        "news",
        "hello",
        ReferenceState::Active,
    )
    .await
    .unwrap()
    .unwrap();
    let headers = current_headers(&state, &user).await;
    let _ = delete(
        State(state.clone()),
        Extension(user.clone()),
        Path(("game".into(), "news".into(), "hello".into())),
        headers.clone(),
    )
    .await
    .unwrap();
    let _ = crate::api::trash::destroy(
        State(state.clone()),
        crate::api::write_authority::WriteAuthority::for_test_headers(
            user,
            &headers,
            crate::api::policy::AuthLevel::Admin,
            Some("game"),
        ),
        Path(("game".into(), "news".into(), "hello".into())),
    )
    .await
    .unwrap();
    assert_eq!(
        references::find(&state.pool, &first.key)
            .await
            .unwrap()
            .unwrap()
            .state,
        2
    );
}

#[tokio::test]
async fn category_delete_database_failure_preserves_files_and_destinations() {
    let tmp = TempDir::new().unwrap();
    let (state, user) = seeded(&tmp).await;
    let first = references::owned(
        &state.pool,
        "post",
        "game",
        "news",
        "hello",
        ReferenceState::Active,
    )
    .await
    .unwrap()
    .unwrap();
    sakka_db::test_support::reject_write(&state.pool, "categories", "DELETE").await;
    let payload = serde_json::from_value(serde_json::json!({"selected_posts":[]})).unwrap();
    let headers = current_headers(&state, &user).await;
    assert!(
        crate::api::categories::delete(
            State(state.clone()),
            Extension(user),
            Path(("game".into(), "news".into())),
            headers,
            Json(payload)
        )
        .await
        .is_err()
    );
    assert!(tmp.path().join("content/game/news/hello.typ").is_file());
    assert!(!tmp.path().join("content/game/general/hello.typ").exists());
    assert!(!tmp.path().join("content/game/general").exists());
    assert!(
        sakka_db::categories::get(&state.pool, "game", "general")
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        references::find(&state.pool, &first.key)
            .await
            .unwrap()
            .unwrap()
            .category,
        "news"
    );
}

#[tokio::test]
async fn category_delete_cannot_move_posts_into_an_unauthorized_space() {
    let tmp = TempDir::new().unwrap();
    let (state, user) = seeded(&tmp).await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('other','Other')")
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO categories(space,slug,name) VALUES('other','news','News')")
        .execute(&state.pool)
        .await
        .unwrap();
    let payload=serde_json::from_value(serde_json::json!({"selected_posts":["hello"],"target_space":"other","target_category":"news"})).unwrap();
    let headers = current_headers(&state, &user).await;
    let error = crate::api::categories::delete(
        State(state),
        Extension(user),
        Path(("game".into(), "news".into())),
        headers,
        Json(payload),
    )
    .await
    .err()
    .unwrap();
    assert_eq!(error.0, axum::http::StatusCode::FORBIDDEN);
    assert!(tmp.path().join("content/game/news/hello.typ").is_file());
}

#[tokio::test]
async fn category_delete_into_private_space_closes_old_public_output() {
    let tmp = TempDir::new().unwrap();
    let (state, user) = seeded(&tmp).await;
    std::fs::write(
        tmp.path().join("content/game/news/hello.typ"),
        "---\ntitle = \"Hello\"\ndate = \"2026-01-01\"\nvisibility = \"public\"\n---\n= Public body",
    )
    .unwrap();
    sqlx::query("INSERT INTO spaces(slug,name,visibility) VALUES('vault','Vault','private')")
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO categories(space,slug,name) VALUES('vault','general','General')")
        .execute(&state.pool)
        .await
        .unwrap();
    references::backfill(&state.pool).await.unwrap();
    sakka_db::permissions::set(&state.pool, user.id, "vault", "space-admin")
        .await
        .unwrap();
    std::fs::create_dir_all(tmp.path().join("content/vault/general")).unwrap();

    let revision = sakka_db::build_revision::read(&state.pool).await.unwrap();
    let mut published = sakka_db::build_revision::guard(&state.pool, revision)
        .await
        .unwrap();
    sakka_db::build_revision::mark_published_in(&mut published, revision)
        .await
        .unwrap();
    published.commit().await.unwrap();

    let _writer = crate::publication::BuildGeneration::begin(&state.output_dir).unwrap();
    let payload = serde_json::from_value(serde_json::json!({
        "selected_posts": ["hello"],
        "target_space": "vault",
        "target_category": "general"
    }))
    .unwrap();
    let headers = current_headers(&state, &user).await;
    let _ = crate::api::categories::delete(
        State(state.clone()),
        Extension(user),
        Path(("game".into(), "news".into())),
        headers,
        Json(payload),
    )
    .await
    .unwrap();
    assert!(
        !sakka_db::build_revision::public_pages_ready(&state.pool)
            .await
            .unwrap(),
        "moving a category's public post into a private space must close old HTML"
    );
}
