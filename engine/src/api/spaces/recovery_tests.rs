//! DB-only space changes release project ownership before queued Git capture.

#[tokio::test]
async fn space_update_releases_its_gate_before_git_followup() {
    let project = tempfile::tempdir().unwrap();
    let pool = sakka_db::test_support::pool().await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
        .execute(&pool)
        .await
        .unwrap();
    let actor = sakka_db::users::create(&pool, "space-admin", "hash", sakka_db::users::Role::Admin)
        .await
        .unwrap();
    sakka_db::permissions::set(&pool, actor, "news", "space-admin")
        .await
        .unwrap();
    let state = std::sync::Arc::new(crate::serve::test_app_state(project.path(), pool).await);
    let change = super::update(
        axum::extract::State(state),
        axum::Extension(crate::api::auth::AuthUser {
            id: actor,
            username: "space-admin".into(),
            role: "admin".into(),
        }),
        axum::extract::Path("news".into()),
        axum::Json(serde_json::from_value(serde_json::json!({"name":"Updated"})).unwrap()),
    );
    let result = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, change).await;
    assert!(
        result.is_ok(),
        "space update waited for Git while retaining the gate Git needs"
    );
    assert_eq!(result.unwrap().unwrap().0.name, "Updated");
}

#[tokio::test]
async fn scoped_space_visibility_waits_for_recovery_before_committing() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("sakka.toml"),
        "title='Test'\nbase_url='http://localhost'\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
        .execute(&pool)
        .await
        .unwrap();
    let actor =
        sakka_db::users::create(&pool, "scoped-admin", "hash", sakka_db::users::Role::Admin)
            .await
            .unwrap();
    sakka_db::permissions::set(&pool, actor, "news", "space-admin")
        .await
        .unwrap();
    let state =
        std::sync::Arc::new(crate::serve::test_app_state(project.path(), pool.clone()).await);
    let gate = crate::mutation_store::recovery::acquire(project.path(), &pool)
        .await
        .unwrap();
    let (mut started, resume) = crate::api::auth::credential_race_tests::install(
        "space-scope-committed",
        &format!("{}:news", state.project_dir.display()),
    );
    let updating = tokio::spawn(crate::api::settings_scoped::patch_space_settings(
        axum::extract::State(state),
        axum::Extension(crate::api::auth::AuthUser {
            id: actor,
            username: "scoped-admin".into(),
            role: "admin".into(),
        }),
        axum::extract::Path("news".into()),
        axum::Json(serde_json::from_value(serde_json::json!({"visibility":"private"})).unwrap()),
    ));
    let early = tokio::time::timeout(std::time::Duration::from_millis(150), &mut started)
        .await
        .is_ok();
    let visibility = sakka_db::spaces::get(&pool, "news")
        .await
        .unwrap()
        .unwrap()
        .visibility;
    drop(gate);
    if !early {
        tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
            .await
            .unwrap()
            .unwrap();
    }
    resume.send(()).unwrap();
    let axum::Json(response) = updating.await.unwrap().unwrap();
    assert_eq!(response.settings.values["visibility"], "private");
    assert!(
        !early,
        "scoped space visibility committed before recovery finished"
    );
    assert_eq!(visibility.as_str(), "public");
}
