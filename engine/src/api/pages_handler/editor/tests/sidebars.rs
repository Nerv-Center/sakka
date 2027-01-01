use super::*;

#[cfg(target_os = "linux")]
#[tokio::test]
async fn article_sidebar_preview_loads_content_without_holding_compiler_capacity() {
    use sakka_content::{
        page_document::PageDocument,
        sidebar_document::{SidebarDraft, SidebarTarget},
    };
    use std::{fs, io::Write, path::Path, time::Duration};

    let (tmp, mut state, token) = app().await;
    let compiler = crate::compiler_process::supervisor::shared();
    Arc::get_mut(&mut state).unwrap().compiler = compiler.clone();
    sakka_db::test_support::seed(&state.pool).await;
    let theme = "vanilla-base";
    let theme_dir = tmp.path().join("themes").join(theme);
    let scaffold = Path::new(env!("CARGO_MANIFEST_DIR")).join("scaffold/themes");
    crate::commands::copy_dir_recursive(&scaffold.join(theme), &theme_dir).unwrap();
    writeln!(
        fs::OpenOptions::new()
            .append(true)
            .open(theme_dir.join("theme.toml"))
            .unwrap(),
        "\n[regions]\nsidebar = true"
    )
    .unwrap();
    sakka_db::theme_assignments::set(&state.pool, "space.game", theme)
        .await
        .unwrap();
    let draft = SidebarDraft {
        title: "Links".into(),
        document: PageDocument {
            theme: Some(theme.into()),
            ..Default::default()
        },
        targets: vec![SidebarTarget::Space {
            slug: "game".into(),
        }],
    };
    sakka_db::sidebars::create(&state.pool, "links", &draft)
        .await
        .unwrap();

    let category = tmp.path().join("content/game/general");
    fs::create_dir_all(&category).unwrap();
    let post = category.join("article.typ");
    let fifo = category.join(".article-fifo");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&post)
            .status()
            .unwrap()
            .success()
    );
    fs::hard_link(&post, &fifo).unwrap();

    // One slot represents an already-running compile. The remaining slot
    // should stay available while the sidebar waits on the article source.
    let occupied = compiler.try_reserve().unwrap();
    let router = crate::api::router(state);
    let open_limit = Duration::from_secs(10);
    let mut sidebar = tokio::spawn(router.clone().oneshot(request(
        "POST",
        "/admin/sidebars/links/preview",
        &token,
        serde_json::json!({"draft": draft, "route": {"kind": "article", "path": "game/general/article"}}),
    )));
    let mut writer = tokio::select! {
        response = &mut sidebar => panic!(
            "Sidebar preview finished before reading the post: {}",
            response.unwrap().unwrap().status()
        ),
        opened = tokio::time::timeout(open_limit, open_article_fifo(&fifo)) => {
            match opened {
                Ok(writer) => writer,
                Err(_) => {
                    // Stop new opens, and use the alias to release an open that
                    // raced the deadline before failing the test.
                    fs::remove_file(&post).unwrap();
                    tokio::select! {
                        _ = &mut sidebar => {}
                        _ = tokio::time::timeout(open_limit, open_article_fifo(&fifo)) => {
                            sidebar.abort();
                        }
                    }
                    panic!("Sidebar preview timed out before reading the post");
                }
            }
        }
    };
    let limit = sakka_db::test_support::HANG_LIMIT;
    let ordinary = tokio::time::timeout(
        limit,
        router.oneshot(request(
            "POST",
            "/preview",
            &token,
            serde_json::json!({"body": "= Ordinary preview"}),
        )),
    )
    .await;
    writer
        .write_all(b"---\ntitle = \"Article\"\ndate = \"2026-01-01\"\n---\n\n= Article\n")
        .unwrap();
    drop(writer);
    drop(occupied);
    let sidebar = tokio::time::timeout(limit, sidebar)
        .await
        .expect("Sidebar preview did not finish after releasing the article")
        .unwrap()
        .unwrap();
    let ordinary = ordinary
        .expect("Ordinary preview exceeded its deadline")
        .unwrap();
    assert_eq!(
        ordinary.status(),
        StatusCode::OK,
        "{}",
        json(ordinary).await
    );
    assert_eq!(sidebar.status(), StatusCode::OK, "{}", json(sidebar).await);
}

#[cfg(target_os = "linux")]
async fn open_article_fifo(path: &std::path::Path) -> std::fs::File {
    use std::os::unix::fs::OpenOptionsExt;
    loop {
        match std::fs::OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(path)
        {
            Ok(writer) => return writer,
            Err(error) if error.raw_os_error() == Some(libc::ENXIO) => {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
            Err(error) => panic!("opening {} for writing: {error}", path.display()),
        }
    }
}

#[tokio::test]
async fn contextual_sidebar_owner_conflicts_return_actionable_409() {
    use sakka_content::sidebar_document::{SidebarDraft, SidebarTarget};
    let (tmp, state, token) = app().await;
    sakka_db::test_support::seed(&state.pool).await;
    let theme = tmp.path().join("themes/news");
    std::fs::create_dir_all(&theme).unwrap();
    std::fs::write(theme.join("theme.toml"), "[regions]\nsidebar=true\n").unwrap();
    let mut page = initial_draft("Release", "blank-sections");
    page.document.theme = Some("news".into());
    page.document.space = Some("game".into());
    sakka_db::page_drafts::create(&state.pool, "release", &page, "blank-sections")
        .await
        .unwrap();
    sakka_db::page_drafts::promote(&state.pool, "release", 0)
        .await
        .unwrap();
    let sidebar = SidebarDraft {
        title: "Links".into(),
        document: serde_json::from_value(
            serde_json::json!({"version":3,"theme":"news","sections":[
                {"id":"links","name":"Links","type":"buttons","items":[
                    {"label":"Home","target":{"kind":"portal","scope":{"kind":"this_space"}}}
                ]}
            ]}),
        )
        .unwrap(),
        targets: vec![SidebarTarget::Page {
            slug: "release".into(),
        }],
    };
    sakka_db::sidebars::create(&state.pool, "links", &sidebar)
        .await
        .unwrap();
    let pending = sakka_db::test_support::enqueue_sidebar(&state.pool, "links", 0, "sidebar-a")
        .await
        .unwrap()
        .unwrap();
    page.document.space = Some("other".into());
    sakka_db::page_drafts::save(&state.pool, "release", &page, 0)
        .await
        .unwrap();
    let router = crate::api::router(state.clone());
    let response = router
        .clone()
        .oneshot(request(
            "POST",
            "/admin/pages/release/publish",
            &token,
            serde_json::json!({"expected_revision":1,"request_id":"page-blocked"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert!(
        json(response)
            .await
            .to_string()
            .contains("Detach and publish")
    );
    sakka_db::publications::terminal(&state.pool, &pending.id, "failed", "Test cancellation")
        .await
        .unwrap();
    sakka_db::test_support::enqueue_page(&state.pool, "release", 1, "page-b")
        .await
        .unwrap()
        .unwrap();
    let response = router
        .oneshot(request(
            "POST",
            "/admin/sidebars/links/publish",
            &token,
            serde_json::json!({"expected_revision":0,"request_id":"sidebar-blocked"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert!(
        json(response)
            .await
            .to_string()
            .contains("Wait for this page's space change")
    );
}

#[tokio::test]
async fn previewing_a_sidebar_where_it_is_not_assigned_is_refused_with_the_reason() {
    use sakka_content::{
        page_document::PageDocument,
        sidebar_document::{SidebarDraft, SidebarTarget},
    };
    let (tmp, state, token) = app().await;
    sakka_db::test_support::seed(&state.pool).await;
    let theme = tmp.path().join("themes/news");
    std::fs::create_dir_all(&theme).unwrap();
    std::fs::write(theme.join("theme.toml"), "[regions]\nsidebar=true\n").unwrap();
    std::fs::create_dir_all(tmp.path().join("content/game/general")).unwrap();
    sakka_db::theme_assignments::set(&state.pool, "space.game", "news")
        .await
        .unwrap();
    let draft = SidebarDraft {
        title: "Links".into(),
        document: PageDocument {
            theme: Some("news".into()),
            ..Default::default()
        },
        targets: vec![SidebarTarget::Space {
            slug: "game".into(),
        }],
    };
    sakka_db::sidebars::create(&state.pool, "links", &draft)
        .await
        .unwrap();
    let router = crate::api::router(state);
    for (route, reason) in [
        (
            serde_json::json!({"kind": "page", "slug": "release"}),
            "Choose an assigned page",
        ),
        (
            serde_json::json!({"kind": "archive", "slug": "other"}),
            "Choose an assigned space",
        ),
        (
            serde_json::json!({"kind": "article", "path": "game/general/absent"}),
            "Public article not found",
        ),
    ] {
        let response = router
            .clone()
            .oneshot(request(
                "POST",
                "/admin/sidebars/links/preview",
                &token,
                serde_json::json!({"draft": draft, "route": route}),
            ))
            .await
            .unwrap();
        let status = response.status();
        let body = json(response).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{route}: {body}");
        assert_eq!(body["error"], reason, "{route}");
    }
}

#[tokio::test]
async fn sidebar_targets_include_unlisted_spaces_but_exclude_private_spaces() {
    let (tmp, state, token) = app().await;
    let theme = tmp.path().join("themes/news");
    std::fs::create_dir_all(&theme).unwrap();
    std::fs::write(theme.join("theme.toml"), "[regions]\nsidebar=true\n").unwrap();
    for visibility in ["public", "unlisted", "private"] {
        sqlx::query(sakka_db::sq(
            "INSERT INTO spaces (slug,name,visibility) VALUES ($1,$2,$3)",
        ))
        .bind(visibility)
        .bind(visibility)
        .bind(visibility)
        .execute(&state.pool)
        .await
        .unwrap();
        sakka_db::theme_assignments::set(&state.pool, &format!("space.{visibility}"), "news")
            .await
            .unwrap();
    }
    let router = crate::api::router(state);
    let response = router
        .oneshot(request(
            "GET",
            "/admin/sidebars/targets",
            &token,
            serde_json::json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let targets: Vec<serde_json::Value> = serde_json::from_slice(&bytes).unwrap();
    let slugs: Vec<_> = targets
        .iter()
        .map(|choice| choice["target"]["slug"].as_str().unwrap())
        .collect();
    assert_eq!(slugs, ["public", "unlisted"]);
}

#[tokio::test]
async fn sidebar_routes_require_admin_and_validate_supported_targets_and_ownership() {
    let (tmp, state, token) = app().await;
    let theme = tmp.path().join("themes/news");
    std::fs::create_dir_all(&theme).unwrap();
    std::fs::write(theme.join("theme.toml"), "[regions]\nsidebar=true\n").unwrap();
    let mut page = initial_draft("News", "blank-sections");
    page.document.theme = Some("news".into());
    sakka_db::page_drafts::create(&state.pool, "news", &page, "blank-sections")
        .await
        .unwrap();
    sakka_db::page_drafts::promote(&state.pool, "news", 0)
        .await
        .unwrap();
    let router = crate::api::router(state.clone());
    for path in [
        "/admin/sidebars",
        "/admin/sidebars/targets",
        "/admin/sidebars/missing/editor",
    ] {
        let response = router
            .clone()
            .oneshot(request("GET", path, "", serde_json::json!({})))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let mut ids = Vec::new();
    for _ in 0..2 {
        let response = router
            .clone()
            .oneshot(request(
                "POST",
                "/admin/sidebars",
                &token,
                serde_json::json!({"title":"Links","theme":"news"}),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .unwrap();
        ids.push(serde_json::from_slice::<serde_json::Value>(&bytes).unwrap());
    }
    for (index, item) in ids.iter_mut().enumerate() {
        item["draft"]["targets"] = serde_json::json!([{"kind":"page","slug":"news"}]);
        let response = router
            .clone()
            .oneshot(request(
                "PUT",
                &format!("/admin/sidebars/{}/editor", item["slug"].as_str().unwrap()),
                &token,
                serde_json::json!({"draft":item["draft"],"expected_revision":0}),
            ))
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            if index == 0 {
                StatusCode::OK
            } else {
                StatusCode::CONFLICT
            }
        );
    }
    let item = &mut ids[1];
    for target in [
        serde_json::json!({"kind":"page","slug":"missing"}),
        serde_json::json!({"kind":"page","slug":"../private"}),
    ] {
        item["draft"]["targets"] = serde_json::json!([target]);
        let response = router
            .clone()
            .oneshot(request(
                "PUT",
                &format!("/admin/sidebars/{}/editor", item["slug"].as_str().unwrap()),
                &token,
                serde_json::json!({"draft":item["draft"],"expected_revision":0}),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
    assert!(
        sakka_db::sidebars::list_published(&state.pool)
            .await
            .unwrap()
            .is_empty()
    );
}
