use super::*;

#[tokio::test]
async fn portal_publish_reports_unpublished_targets_as_authoring_conflicts() {
    let (_tmp, state, admin) = app().await;
    let (_, page) = call(
        state.clone(),
        &admin,
        "POST",
        "/spaces/news/pages",
        json!({"title":"Cast","slug":"cast"}),
    )
    .await;
    let portal = json!({"document":{"version":3,"sections":[{"id":"links","name":"Links","type":"buttons","items":[{"label":"Cast","target":{"kind":"page","scope":{"kind":"this_space"},"key":page["key"]}}]}]}});
    let (status, saved) = call(
        state.clone(),
        &admin,
        "PUT",
        "/spaces/news/portal/editor",
        json!({"draft":portal,"expected_revision":0}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, error) = call(
        state,
        &admin,
        "POST",
        "/spaces/news/portal/publish",
        json!({"expected_revision":saved["revision"],"request_id":"unpublished-target"}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{error}");
    assert_eq!(error["error"], "Destination page is not published");
}

#[tokio::test]
async fn owned_page_database_failures_are_not_exposed_as_conflicts() {
    let (_tmp, state, admin) = app().await;
    sakka_db::test_support::reject_write(&state.pool, "space_pages", "INSERT").await;
    let (status, body) = call(
        state,
        &admin,
        "POST",
        "/spaces/news/pages",
        json!({"title":"Cast","slug":"cast"}),
    )
    .await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    assert_eq!(body["error"], "Internal server error");
}

#[tokio::test]
async fn every_owned_endpoint_checks_space_permission_and_customization() {
    let (_tmp, state, admin) = app().await;
    let (_, page) = call(
        state.clone(),
        &admin,
        "POST",
        "/spaces/news/pages",
        json!({"title":"Cast","slug":"cast"}),
    )
    .await;
    let key = page["key"].as_str().unwrap();
    let (id, member) = user(&state.pool, "designer", sakka_db::users::Role::User).await;
    let page_body = json!({"draft":page["draft"],"expected_revision":1});
    let menu_body = json!({"draft":{"version":1,"menus":{"header":[]}},"expected_revision":0});
    let routes = vec![
        ("GET", "pages".into(), json!(null)),
        ("GET", "pages/templates".into(), json!(null)),
        (
            "POST",
            "pages".into(),
            json!({"title":"Blocked","slug":"blocked"}),
        ),
        ("GET", format!("pages/{key}/editor"), json!(null)),
        ("PUT", format!("pages/{key}/editor"), page_body.clone()),
        ("DELETE", format!("pages/{key}"), json!(null)),
        ("GET", format!("pages/{key}/catalog"), json!(null)),
        (
            "POST",
            format!("pages/{key}/preview"),
            json!({"draft":page["draft"]}),
        ),
        (
            "POST",
            format!("pages/{key}/publish"),
            json!({"expected_revision":1}),
        ),
        (
            "GET",
            format!("pages/{key}/publications/missing"),
            json!(null),
        ),
        ("GET", "navigation/editor".into(), json!(null)),
        ("PUT", "navigation/editor".into(), menu_body.clone()),
        ("GET", "navigation/catalog".into(), json!(null)),
        (
            "POST",
            "navigation/preview".into(),
            json!({"draft":menu_body["draft"]}),
        ),
        (
            "POST",
            "navigation/publish".into(),
            json!({"expected_revision":0}),
        ),
        ("GET", "navigation/publications/missing".into(), json!(null)),
        ("GET", "destinations".into(), json!(null)),
        ("GET", format!("destinations/{key}/sections"), json!(null)),
    ];
    for disabled in [false, true] {
        if disabled {
            sakka_db::permissions::set(&state.pool, id, "news", "space-admin")
                .await
                .unwrap();
            sakka_db::settings::set(
                &state.pool,
                &sakka_db::settings::space_customization_key("news"),
                "false",
            )
            .await
            .unwrap();
        }
        for (method, suffix, body) in &routes {
            let (status, result) = call(
                state.clone(),
                &member,
                method,
                &format!("/spaces/news/{suffix}"),
                body.clone(),
            )
            .await;
            assert_eq!(
                status,
                StatusCode::FORBIDDEN,
                "{method} {suffix} disabled={disabled}: {result}"
            );
        }
    }
}

#[tokio::test]
async fn duplicate_pages_keep_sections_private_and_cannot_copy_another_owner() {
    let (_tmp, state, admin) = app().await;
    let (_, page) = call(
        state.clone(),
        &admin,
        "POST",
        "/spaces/news/pages",
        json!({"title":"Release","slug":"release","template":"game-release"}),
    )
    .await;
    let key = page["key"].as_str().unwrap();
    let (status, copy) = call(
        state.clone(),
        &admin,
        "POST",
        "/spaces/news/pages",
        json!({"title":"Release copy","slug":"copy","copy_from":key}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{copy}");
    assert_ne!(copy["key"], page["key"]);
    assert_eq!(copy["draft"]["document"], page["draft"]["document"]);
    assert!(copy["published_revision"].is_null());
    assert_eq!(
        call(
            state.clone(),
            &admin,
            "POST",
            "/spaces/other/pages",
            json!({"title":"Bad","slug":"copy","copy_from":key})
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn destination_keys_and_portal_sections_do_not_leak_foreign_drafts() {
    let (_tmp, state, admin) = app().await;
    sakka_db::content_references::backfill(&state.pool)
        .await
        .unwrap();
    let (_, own) = call(
        state.clone(),
        &admin,
        "POST",
        "/spaces/news/pages",
        json!({"title":"Cast", "slug":"cast"}),
    )
    .await;
    let (_, foreign) = call(
        state.clone(),
        &admin,
        "POST",
        "/spaces/other/pages",
        json!({"title":"Secret draft", "slug":"secret"}),
    )
    .await;
    let key = own["key"].as_str().unwrap();
    let (status, found) = call(
        state.clone(),
        &admin,
        "GET",
        &format!("/spaces/news/destinations?key={key}"),
        json!(null),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{found}");
    assert_eq!(found["items"].as_array().unwrap().len(), 1);
    assert_eq!(found["items"][0]["published"], false);
    let foreign_key = foreign["key"].as_str().unwrap();
    let (status, hidden) = call(
        state.clone(),
        &admin,
        "GET",
        &format!("/spaces/news/destinations?key={foreign_key}"),
        json!(null),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{hidden}");
    assert!(hidden["items"].as_array().unwrap().is_empty());
    let (status, sections) = call(
        state,
        &admin,
        "GET",
        "/spaces/news/destinations/portal/sections",
        json!(null),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sections}");
    assert!(sections.as_array().unwrap().is_empty());
}

#[tokio::test]
async fn far_future_posts_of_other_spaces_stay_out_of_destinations() {
    let (_tmp, state, admin) = app().await;
    for (slug, publish_at) in [
        ("earlier", "2000-01-01T00:00:00Z"),
        ("later", "9999-12-31T23:59:59-23:59"),
    ] {
        sqlx::query(sakka_db::sq("INSERT INTO posts(space,category,slug,title,date,content_type,file_mtime,publish_at) VALUES('other','general',$1,$1,'2026-01-01','blog',0,$2)"))
            .bind(slug)
            .bind(publish_at)
            .execute(&state.pool)
            .await
            .unwrap();
    }
    sakka_db::content_references::backfill(&state.pool)
        .await
        .unwrap();
    let mut found = vec![];
    for slug in ["earlier", "later"] {
        let reference = sakka_db::content_references::owned(
            &state.pool,
            "post",
            "other",
            "general",
            slug,
            sakka_db::content_references::ReferenceState::Active,
        )
        .await
        .unwrap()
        .unwrap();
        let (status, page) = call(
            state.clone(),
            &admin,
            "GET",
            &format!("/spaces/news/destinations?key={}", reference.key),
            json!(null),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{page}");
        found.push(page["items"].as_array().unwrap().len());
    }
    assert_eq!(found, [1, 0]);
}

#[tokio::test]
async fn supporting_page_starters_reuse_sections_without_global_page_access() {
    let (_tmp, state, _) = app().await;
    let (id, token) = user(&state.pool, "designer", sakka_db::users::Role::User).await;
    sakka_db::permissions::set(&state.pool, id, "news", "space-admin")
        .await
        .unwrap();
    let (status, templates) = call(
        state.clone(),
        &token,
        "GET",
        "/spaces/news/pages/templates",
        json!(null),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{templates}");
    assert_eq!(templates.as_array().unwrap().len(), 2);
    let (status, page) = call(
        state.clone(),
        &token,
        "POST",
        "/spaces/news/pages",
        json!({"title":"Release", "slug":"release", "template":"game-release"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{page}");
    assert_eq!(
        page["draft"]["document"]["sections"]
            .as_array()
            .unwrap()
            .len(),
        6
    );
    assert!(page["draft"]["document"]["theme"].is_null());
    assert!(page["draft"]["document"]["space"].is_null());
    assert!(
        sakka_db::pages::list_full(&state.pool)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        call(
            state.clone(),
            &token,
            "POST",
            "/spaces/news/pages",
            json!({"title":"Code", "slug":"code", "template":"blank-code"})
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn owned_page_routes_preserve_owner_and_private_drafts() {
    let (tmp, state, token) = app().await;
    let (status, page) = call(
        state.clone(),
        &token,
        "POST",
        "/spaces/news/pages",
        json!({"title":"Cast","slug":"cast"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{page}");
    let key = page["key"].as_str().unwrap();
    let path = format!("/spaces/news/pages/{key}/editor");
    assert_eq!(page["public_url"], "http://localhost/blogs/news/cast/");
    let mut draft = page["draft"].clone();
    draft["title"] = json!("Characters");
    let (status, saved) = call(
        state.clone(),
        &token,
        "PUT",
        &path,
        json!({"draft":draft,"expected_revision":1}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["revision"], 2);
    assert_eq!(
        call(
            state.clone(),
            &token,
            "PUT",
            &path,
            json!({"draft":draft,"expected_revision":1})
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        call(
            state.clone(),
            &token,
            "GET",
            &format!("/spaces/other/pages/{key}/editor"),
            json!(null)
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            state.clone(),
            &token,
            "DELETE",
            &format!("/spaces/other/pages/{key}"),
            json!(null)
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let (status, list) = call(
        state.clone(),
        &token,
        "GET",
        "/spaces/news/pages?q=Characters&limit=1",
        json!(null),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["total"], 1);
    assert!(list["items"][0].get("document").is_none());
    assert!(
        sakka_db::space_pages::list_published(&state.pool)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(!tmp.path().join("content/news/_pages").exists());
}

#[tokio::test]
async fn deleting_a_published_space_page_closes_old_public_output() {
    let (_tmp, state, token) = app().await;
    let (status, page) = call(
        state.clone(),
        &token,
        "POST",
        "/spaces/news/pages",
        json!({"title":"Synthetic page","slug":"ctf-page"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{page}");
    let key = page["key"].as_str().unwrap();
    sqlx::query(sakka_db::sq(
        "UPDATE space_pages SET published_json=draft_json,published_slug=draft_slug,published_revision=revision WHERE page_key=$1",
    ))
    .bind(key)
    .execute(&state.pool)
    .await
    .unwrap();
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
    let (status, _) = call(
        state.clone(),
        &token,
        "DELETE",
        &format!("/spaces/news/pages/{key}"),
        json!(null),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(
        !sakka_db::build_revision::public_pages_ready(&state.pool)
            .await
            .unwrap(),
        "deleting a published space page must close the old public generation"
    );
}

#[tokio::test]
async fn page_and_navigation_routes_require_owner_customization_and_script_privileges() {
    let (_tmp, state, admin) = app().await;
    let (_, page) = call(
        state.clone(),
        &admin,
        "POST",
        "/spaces/news/pages",
        json!({"title":"Cast","slug":"cast"}),
    )
    .await;
    let key = page["key"].as_str().unwrap_or("unknown");
    let (id, member) = user(&state.pool, "owner", sakka_db::users::Role::User).await;
    sakka_db::permissions::set(&state.pool, id, "news", "space-admin")
        .await
        .unwrap();
    for (method, suffix) in [
        ("GET", "pages"),
        ("POST", "pages"),
        ("GET", "navigation/editor"),
        ("PUT", "navigation/editor"),
        ("GET", "destinations"),
    ] {
        assert_eq!(
            call(
                state.clone(),
                &member,
                method,
                &format!("/spaces/other/{suffix}"),
                json!({})
            )
            .await
            .0,
            StatusCode::FORBIDDEN,
            "{suffix}"
        );
    }
    let mut draft = page["draft"].clone();
    draft["document"]["script"] = json!("admin-script");
    assert_eq!(
        call(
            state.clone(),
            &member,
            "PUT",
            &format!("/spaces/news/pages/{key}/editor"),
            json!({"draft":draft,"expected_revision":1})
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let (status, nav) = call(
        state.clone(),
        &member,
        "GET",
        "/spaces/news/navigation/editor",
        json!(null),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{nav}");
    assert_eq!(nav["revision"], 0);
    assert!(
        sakka_db::space_navigation::get(&state.pool, "news")
            .await
            .unwrap()
            .is_none()
    );
    let (status, saved) = call(
        state.clone(),
        &member,
        "PUT",
        "/spaces/news/navigation/editor",
        json!({"draft":{"version":1,"menus":{"header":[]}},"expected_revision":0}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["revision"], 1);
    assert!(
        sakka_db::space_navigation::list_published(&state.pool)
            .await
            .unwrap()
            .is_empty()
    );
}

/// Three posts in the space `other`, each published at `publish_at` and
/// written by `author`, and the first page of two of `other`'s posts that
/// `token` finds from `news`.
async fn first_destination_page_of_other_posts(
    state: Arc<crate::serve::AppState>,
    token: &str,
    author: Option<i64>,
    publish_at: &str,
) -> Value {
    for slug in ["first", "second", "third"] {
        sqlx::query(sakka_db::sq(
            "INSERT INTO posts(space,category,slug,title,date,content_type,file_mtime,publish_at,author_id) \
             VALUES('other','general',$1,$1,'2026-01-01','blog',0,$2,$3)",
        ))
        .bind(slug)
        .bind(publish_at)
        .bind(author)
        .execute(&state.pool)
        .await
        .unwrap();
    }
    sakka_db::content_references::backfill(&state.pool)
        .await
        .unwrap();
    let other = sakka_db::content_references::at_address(&state.pool, "space", "", "", "other")
        .await
        .unwrap()
        .unwrap();
    let (status, page) = call(
        state,
        token,
        "GET",
        &format!(
            "/spaces/news/destinations?kind=post&owner={}&limit=2",
            other.key
        ),
        json!(null),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{page}");
    page
}

/// A post the destination list leaves out for its publication time is left
/// out by the query, so a page with a next cursor is never cut short.
#[tokio::test]
async fn a_destination_page_is_not_cut_short_by_an_unreadable_publication_time() {
    let (_tmp, state, admin) = app().await;
    let page = first_destination_page_of_other_posts(state, &admin, None, "not a time").await;
    let items = page["items"].as_array().unwrap().len();
    assert!(items == 2 || page["next_cursor"].is_null(), "{page}");
}

/// Its author may read a scheduled post, but another space's scheduled post
/// is no destination: the query leaves it out rather than counting it toward
/// the page.
#[tokio::test]
async fn a_destination_page_is_not_cut_short_by_its_viewers_scheduled_posts() {
    let (_tmp, state, _) = app().await;
    let (writer, token) = user(&state.pool, "writer", sakka_db::users::Role::Admin).await;
    let page =
        first_destination_page_of_other_posts(state, &token, Some(writer), "9999-12-31T23:59:59Z")
            .await;
    assert_eq!(page["items"], json!([]), "{page}");
    assert!(page["next_cursor"].is_null(), "{page}");
}
