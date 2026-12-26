use super::*;
#[test]
fn initialized_runtime_journal_requires_database_publication_inputs() {
    let project = tempfile::tempdir().unwrap();
    std::fs::create_dir(project.path().join(crate::project_lock::STORE)).unwrap();
    std::fs::write(
        project
            .path()
            .join(crate::project_lock::STORE)
            .join("format"),
        crate::project_lock::FORMAT,
    )
    .unwrap();
    assert!(database_evidence(project.path()).unwrap());
}

#[cfg(not(feature = "postgres"))]
#[test]
fn configured_invalid_database_never_falls_back_to_mutable_source() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("sakka.sqlite"), "not a database").unwrap();
    let output = project.path().join("alternate-output");
    assert!(database_evidence(project.path()).unwrap());
    assert!(build(project.path(), &output, false).is_err());
    // Acquiring the stable output writer can initialize an empty store, but
    // invalid database inputs must never activate a public generation.
    assert!(crate::publication::Snapshot::open(&output).is_err());
    assert!(!output.join("index.html").exists());
}

#[cfg(all(feature = "serve", feature = "sqlite"))]
#[test]
fn publication_recovery_is_reported_before_loading_the_site_config() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("sakka.toml"), "invalid = [").unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let pool = sakka_db::init(project.path()).await.unwrap();
        sqlx::query("INSERT INTO publication_operations (id, request_id, resource_kind, resource_id, revision, snapshot_json, status, created_at, updated_at) VALUES ('pending', 'pending', 'page', 1, 1, '{}', 'building', 1, 1)")
            .execute(&pool)
            .await
            .unwrap();
        pool.close().await;
    });

    let error = build(project.path(), &project.path().join("public"), false).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Publication recovery is pending"),
        "{error}"
    );
}

#[cfg(not(feature = "postgres"))]
#[test]
fn a_build_without_a_database_lists_every_space_on_the_home() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"https://example.com\"\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(project.path()).unwrap();
    std::fs::create_dir_all(project.path().join("content/news/general")).unwrap();
    std::fs::write(
        project.path().join("content/news/_space.toml"),
        "name = \"News desk\"\n",
    )
    .unwrap();
    assert!(!database_evidence(project.path()).unwrap());
    let output = project.path().join("public");
    build(project.path(), &output, false).unwrap();
    let snapshot = crate::publication::Snapshot::open(&output).unwrap();
    let html = std::fs::read_to_string(snapshot.path().join("index.html")).unwrap();
    assert!(html.contains(r#"<div id="home-portal" class="section-page">"#));
    assert!(html.contains(">News desk<"));
    assert_eq!(html.matches(r#"class="space-card sakka-card"#).count(), 1);
}
#[cfg(all(feature = "serve", feature = "sqlite"))]
#[test]
fn cli_frozen_overlay_never_promotes_or_exports_even_on_normal_output() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("sakka.toml"),
        "title='CLI'\nbase_url='https://example.test'\n",
    )
    .unwrap();
    std::fs::create_dir_all(project.path().join("content/news/articles")).unwrap();
    crate::commands::restore_default_theme(project.path()).unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let pool = runtime.block_on(sakka_db::init(project.path())).unwrap();
    runtime.block_on(async {
        sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
            .execute(&pool)
            .await
            .unwrap();
        let actor = sakka_db::test_support::writer(
            &pool,
            sakka_db::users::create(&pool, "writer", "x", sakka_db::users::Role::User)
                .await
                .unwrap(),
        )
        .await;
        sakka_db::permissions::set(&pool, actor.user_id, "news", "author")
            .await
            .unwrap();
        let document = sakka_content::content::source_envelope::SourceEnvelope::parse(
            "---\ntitle='Private draft'\ndate='2026-10-27'\n---\nPRIVATE BODY".into(),
        )
        .unwrap()
        .draft();
        let state = sakka_db::post_documents::create_document(
            &pool,
            actor.grant(),
            sakka_db::post_documents::CreateDocumentRequest {
                mode: sakka_db::post_documents::SaveMode {
                    kind: sakka_db::post_documents::SaveKind::Explicit,
                    edit_session: None,
                    schedule_version: None,
                },
                space: "news".into(),
                category: "articles".into(),
                slug: Some("entry".into()),
                title_slug: None,
                request_id: uuid::Uuid::new_v4().to_string(),
                draft_session_id: uuid::Uuid::new_v4().to_string(),
                document,
            },
        )
        .await
        .unwrap();
        sakka_db::publications::posts::enqueue_post(
            &pool,
            actor.grant(),
            &state.post_id,
            "1",
            &uuid::Uuid::new_v4().to_string(),
        )
        .await
        .unwrap();
    });
    for output in ["public", "alternate-output"] {
        build(project.path(), &project.path().join(output), false).unwrap();
        let public = crate::publication::Snapshot::open(&project.path().join(output)).unwrap();
        assert!(!public.path().join("blogs/news/articles/entry").exists());
    }
    runtime.block_on(async {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM post_document_heads WHERE published_revision IS NOT NULL",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(count, 0);
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_export_generations")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 0);
        let count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM publication_operations WHERE status='queued'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(count, 1);
        pool.close().await;
    });
    assert!(
        !project
            .path()
            .join("content/news/articles/entry.typ")
            .exists()
    );
}

#[cfg(all(feature = "serve", feature = "sqlite"))]
#[test]
fn the_built_site_leaves_out_the_posts_blocked_before_they_were_due() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("sakka.toml"),
        "title='CLI'\nbase_url='https://example.test'\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(project.path()).unwrap();
    let category = project.path().join("content/news/articles");
    std::fs::create_dir_all(&category).unwrap();
    let authors = ["kept", "disabled", "removed"];
    for slug in authors {
        std::fs::write(
            category.join(format!("{slug}.typ")),
            format!(
                "---\ntitle = \"{slug}\"\ndate = \"2026-10-27\"\n\
                 publish_at = \"2020-01-01T00:00:00Z\"\n---\nBody\n"
            ),
        )
        .unwrap();
    }
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let pool = sakka_db::init(project.path()).await.unwrap();
        sqlx::query("INSERT INTO spaces(slug,name,space_type) VALUES('news','News','blog')")
            .execute(&pool)
            .await
            .unwrap();
        sakka_db::posts::sync_from_dir(&pool, &project.path().join("content"))
            .await
            .unwrap();
        let mut accounts = Vec::new();
        for name in authors {
            let author = sakka_db::users::create(&pool, name, "x", sakka_db::users::Role::User)
                .await
                .unwrap();
            sakka_db::permissions::set(&pool, author, "news", "author")
                .await
                .unwrap();
            let set = sqlx::query("UPDATE posts SET author_id=$1 WHERE slug=$2")
                .bind(author)
                .bind(name)
                .execute(&pool)
                .await
                .unwrap();
            assert_eq!(set.rows_affected(), 1);
            accounts.push((name, author));
        }
        sakka_db::test_support::lose_access_before_due(&pool, async {
            for (name, author) in accounts {
                match name {
                    "disabled" => {
                        let actor = sakka_db::grant_authority::GrantActor::GlobalToken;
                        sakka_db::users::set_disabled_authorized(&pool, author, true, actor)
                            .await
                            .unwrap();
                    }
                    "removed" => sakka_db::permissions::delete(&pool, author, "news")
                        .await
                        .unwrap(),
                    _ => {}
                }
            }
        })
        .await;
        pool.close().await;
    });
    let output = project.path().join("public");
    build(project.path(), &output, false).unwrap();
    let public = crate::publication::Snapshot::open(&output).unwrap();
    let on_site = authors.map(|slug| {
        public
            .path()
            .join(format!("blogs/news/articles/{slug}/index.html"))
            .exists()
    });
    assert_eq!(on_site, [true, false, false]);
}
