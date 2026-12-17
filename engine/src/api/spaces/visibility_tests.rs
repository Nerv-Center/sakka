//! Space visibility through the API: public and unlisted spaces are readable
//! without a role, only public spaces are listed, and a stored visibility that
//! is empty or not public, unlisted or private counts as private.

use super::*;
use axum::extract::Query;
use axum::http::StatusCode;
use tempfile::TempDir;

/// The three visibilities next to values an unchecked write or a hand-edited
/// `_space.toml` can leave in the spaces table.
const STORED: [(&str, &str); 6] = [
    ("open", "public"),
    ("hidden", "unlisted"),
    ("closed", "private"),
    ("empty", ""),
    ("capitalised", "Private"),
    ("members", "members"),
];

async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
    let pool = sakka_db::test_support::pool().await;
    Arc::new(crate::serve::test_app_state(tmp, pool).await)
}

/// One space per entry of [`STORED`], each holding one published public post
/// tagged with the space's slug.
async fn seed_spaces(state: &AppState) {
    for (space, stored) in STORED {
        sqlx::query(sakka_db::sq(
            "INSERT INTO spaces (slug, name, visibility) VALUES ($1, $2, $3)",
        ))
        .bind(space)
        .bind(space)
        .bind(stored)
        .execute(&state.pool)
        .await
        .unwrap();
        sakka_db::posts::upsert(
            &state.pool,
            &sakka_db::posts::PostRow {
                space: space.into(),
                category: "general".into(),
                slug: format!("in-{space}"),
                title: space.into(),
                date: "2026-01-01".into(),
                summary: None,
                draft: false,
                sticky: false,
                visibility: PostVisibility::Public,
                publish_at: None,
                content_type: "post".into(),
                parent_category: None,
                parent_slug: None,
                tags: format!("[\"{space}\"]"),
                file_mtime: 1,
                author_id: None,
                license: None,
                cover: None,
            },
        )
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn public_space_reads_hide_infrastructure_assignments() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_spaces(&state).await;
    sqlx::query(sakka_db::sq(
        "UPDATE spaces SET git_remote = $1, backend_name = $2 WHERE slug = $3",
    ))
    .bind("ctf-internal-remote")
    .bind("ctf-private-backend")
    .bind("open")
    .execute(&state.pool)
    .await
    .unwrap();

    let Json(spaces) = list(
        State(state.clone()),
        HeaderMap::new(),
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
    )
    .await
    .unwrap();
    let listed =
        serde_json::to_value(spaces.into_iter().find(|space| space.slug == "open")).unwrap();
    println!("anonymous /api/spaces: {listed}");
    assert!(listed["git_remote"].is_null());
    assert!(listed["backend_name"].is_null());

    let Json(space) = get_one(
        State(state.clone()),
        Path("open".into()),
        HeaderMap::new(),
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
    )
    .await
    .unwrap();
    let direct = serde_json::to_value(space).unwrap();
    println!("anonymous /api/spaces/open: {direct}");
    assert!(direct["git_remote"].is_null());
    assert!(direct["backend_name"].is_null());

    let (_, reader_headers) = member_of_every_space(&state).await;
    let Json(reader_view) = get_one(
        State(state.clone()),
        Path("open".into()),
        reader_headers,
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
    )
    .await
    .unwrap();
    let reader_view = serde_json::to_value(reader_view).unwrap();
    assert!(reader_view["git_remote"].is_null());
    assert!(reader_view["backend_name"].is_null());

    let admin_id = sakka_db::users::create(
        &state.pool,
        "metadata-admin",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::sessions::create(&state.pool, "metadata-admin-session", admin_id, 3600)
        .await
        .unwrap();
    state
        .session_cache
        .insert(
            crate::api::auth::sha256_hex("metadata-admin-session"),
            AuthUser {
                id: admin_id,
                username: "metadata-admin".into(),
                role: "admin".into(),
            },
        )
        .await;
    let mut admin_headers = HeaderMap::new();
    admin_headers.insert(
        "authorization",
        "Bearer metadata-admin-session".parse().unwrap(),
    );
    let Json(admin_view) = get_one(
        State(state),
        Path("open".into()),
        admin_headers,
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
    )
    .await
    .unwrap();
    let admin_view = serde_json::to_value(admin_view).unwrap();
    assert_eq!(admin_view["git_remote"], "ctf-internal-remote");
    assert_eq!(admin_view["backend_name"], "ctf-private-backend");
}

/// A user with a reader role in every seeded space, and request headers that
/// carry their session.
async fn member_of_every_space(state: &AppState) -> (AuthUser, HeaderMap) {
    let id = sakka_db::users::create(
        &state.pool,
        "member",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    for (space, _) in STORED {
        sakka_db::permissions::set(&state.pool, id, space, "reader")
            .await
            .unwrap();
    }
    let user = AuthUser {
        id,
        username: "member".into(),
        role: "user".into(),
    };
    let session = "space-visibility-member-session";
    sakka_db::sessions::create(&state.pool, session, id, 3600)
        .await
        .unwrap();
    state
        .session_cache
        .insert(crate::api::auth::sha256_hex(session), user.clone())
        .await;
    let mut headers = HeaderMap::new();
    headers.insert(
        "authorization",
        format!("Bearer {session}").parse().unwrap(),
    );
    (user, headers)
}

#[tokio::test]
async fn anonymous_post_feed_lists_only_public_spaces() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_spaces(&state).await;

    let Json(posts) = crate::api::posts::list_all(
        State(state),
        Query(crate::api::posts::PaginationParams {
            limit: None,
            offset: None,
        }),
    )
    .await
    .unwrap();

    let spaces: Vec<String> = posts.into_iter().map(|post| post.space).collect();
    assert_eq!(spaces, ["open"]);
}

#[tokio::test]
async fn anonymous_tag_list_lists_only_public_spaces() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_spaces(&state).await;

    let Json(tags) = crate::api::tags::list(State(state)).await.unwrap();

    let names: Vec<&str> = tags.iter().map(|tag| tag.name.as_str()).collect();
    assert_eq!(names, ["open"]);
}

/// The feed and tag list leave an unlisted space out, but anyone with its
/// address can still list its posts.
#[tokio::test]
async fn an_unlisted_space_lists_its_own_posts_without_a_role() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_spaces(&state).await;
    let category = tmp.path().join("content/hidden/general");
    std::fs::create_dir_all(&category).unwrap();
    std::fs::write(
        category.join("in-hidden.typ"),
        "---\ntitle = \"hidden\"\ndate = \"2026-01-01\"\nvisibility = \"public\"\n---\n= hidden",
    )
    .unwrap();

    let Json(posts) = crate::api::posts::list(
        State(state),
        Path(("hidden".into(), "general".into())),
        HeaderMap::new(),
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
    )
    .await
    .unwrap();

    let listed = serde_json::to_value(&posts).unwrap();
    let slugs: Vec<&str> = listed
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|post| post["slug"].as_str())
        .collect();
    assert_eq!(slugs, ["in-hidden"]);
}

#[tokio::test]
async fn reading_a_space_needs_a_role_unless_it_is_public_or_unlisted() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_spaces(&state).await;
    let (_, member) = member_of_every_space(&state).await;

    let mut statuses = Vec::new();
    for (space, _) in STORED {
        let mut read = Vec::new();
        for headers in [HeaderMap::new(), member.clone()] {
            let status = match crate::api::posts::list(
                State(state.clone()),
                Path((space.into(), "general".into())),
                headers,
                crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
            )
            .await
            {
                Ok(_) => StatusCode::OK,
                Err(error) => error.0,
            };
            read.push(status);
        }
        statuses.push((space, read[0], read[1]));
    }

    let ok = StatusCode::OK;
    let hidden = StatusCode::NOT_FOUND;
    assert_eq!(
        statuses,
        [
            ("open", ok, ok),
            ("hidden", ok, ok),
            ("closed", hidden, ok),
            ("empty", hidden, ok),
            ("capitalised", hidden, ok),
            ("members", hidden, ok),
        ]
    );
}

#[tokio::test]
async fn space_directory_lists_only_public_spaces() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_spaces(&state).await;

    let Json(spaces) = list(
        State(state),
        HeaderMap::new(),
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
    )
    .await
    .unwrap();

    let slugs: Vec<&str> = spaces.iter().map(|space| space.slug.as_str()).collect();
    assert_eq!(slugs, ["open"]);
}

/// A signed-in user without a role learns nothing about a space that needs
/// one, the same answer a missing space gets.
#[tokio::test]
async fn permissions_hide_a_space_that_needs_a_role_from_non_members() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_spaces(&state).await;
    let outsider = AuthUser {
        id: sakka_db::users::create(
            &state.pool,
            "outsider",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        )
        .await
        .unwrap(),
        username: "outsider".into(),
        role: "user".into(),
    };

    let mut statuses = Vec::new();
    for (space, _) in STORED {
        let status = match crate::api::space_role_handler::get_my_permission(
            State(state.clone()),
            Extension(outsider.clone()),
            Path(space.into()),
        )
        .await
        {
            Ok(Json(permission)) => {
                assert!(permission.can_read, "{space} answered without read access");
                StatusCode::OK
            }
            Err(error) => error.0,
        };
        statuses.push((space, status));
    }

    let ok = StatusCode::OK;
    let hidden = StatusCode::NOT_FOUND;
    assert_eq!(
        statuses,
        [
            ("open", ok),
            ("hidden", ok),
            ("closed", hidden),
            ("empty", hidden),
            ("capitalised", hidden),
            ("members", hidden),
        ]
    );
}

/// Values a request can send that are not exactly public, unlisted or private.
const REFUSED: [&str; 4] = ["", "Private", "members", " public"];

async fn admin(state: &AppState) -> AuthUser {
    let id = sakka_db::users::create(
        &state.pool,
        "admin",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    AuthUser {
        id,
        username: "admin".into(),
        role: "admin".into(),
    }
}

fn new_space(name: &str, visibility: Option<&str>) -> CreateSpace {
    CreateSpace {
        name: name.to_string(),
        description: None,
        theme: None,
        space_type: None,
        layout: None,
        sections: None,
        cover: None,
        cover_remix_id: None,
        cover_video: None,
        card_label: None,
        accent_color: None,
        card_source: None,
        card_animation: None,
        visibility: visibility.map(str::to_string),
        default_visibility: None,
        default_license: None,
    }
}

fn visibility_change(visibility: &str) -> UpdateSpace {
    UpdateSpace {
        name: None,
        description: None,
        theme: None,
        space_type: None,
        layout: None,
        sections: None,
        cover: None,
        cover_remix_id: None,
        cover_video: None,
        card_label: None,
        accent_color: None,
        card_source: None,
        card_animation: None,
        visibility: Some(visibility.to_string()),
        default_visibility: None,
        default_license: None,
        backend_name: None,
        git_remote: None,
    }
}

async fn stored_visibility(state: &AppState, slug: &str) -> String {
    sqlx::query_scalar(sakka_db::sq(
        "SELECT visibility FROM spaces WHERE slug = $1",
    ))
    .bind(slug)
    .fetch_one(&state.pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn a_space_made_private_by_a_dropped_update_still_reopens_the_public_site() {
    let tmp = TempDir::new().unwrap();
    // The files a site build needs, for the one space this test changes.
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title='Test'\nbase_url='http://localhost'\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    std::fs::create_dir_all(tmp.path().join("content/open/general")).unwrap();
    let state = make_state(tmp.path()).await;
    sqlx::query(sakka_db::sq(
        "INSERT INTO spaces (slug, name, visibility) VALUES ('open', 'open', 'public')",
    ))
    .execute(&state.pool)
    .await
    .unwrap();
    let admin = admin(&state).await;
    state.build_queue.build().await.unwrap();
    assert!(
        sakka_db::build_revision::public_pages_ready(&state.pool)
            .await
            .unwrap()
    );

    let requested = state.build_queue.requested();
    let (started, resume) =
        crate::api::auth::credential_race_tests::install("space-update-saved", "admin");
    let held = tokio::spawn(update(
        State(state.clone()),
        Extension(admin),
        Path("open".into()),
        Json(visibility_change("private")),
    ));
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .expect("the update must reach its save")
        .unwrap();
    held.abort();
    assert!(held.await.unwrap_err().is_cancelled());
    drop(resume);

    // The save goes on in its own task once the request is gone; wait for
    // it to request its build before waiting for the build.
    let deadline = tokio::time::Instant::now() + sakka_db::test_support::HANG_LIMIT;
    while state.build_queue.requested() == requested {
        assert!(
            tokio::time::Instant::now() < deadline,
            "a space made private by a dropped update requested no build"
        );
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, state.build_queue.idle())
        .await
        .expect("the build queue must go idle");
    assert_eq!(stored_visibility(&state, "open").await, "private");
    assert!(
        sakka_db::build_revision::public_pages_ready(&state.pool)
            .await
            .unwrap(),
        "a space made private by a dropped update left the public site closed"
    );
}

/// Open or close the publication gate directly: closed means a privacy change
/// no activated build contains yet.
async fn set_public_pages_ready(state: &AppState, ready: bool) {
    let sql = if ready {
        "UPDATE public_build_state SET published_revision = privacy_revision WHERE id = 1"
    } else {
        "UPDATE public_build_state SET revision = revision + 1, \
         privacy_revision = revision + 1 WHERE id = 1"
    };
    sqlx::query(sql).execute(&state.pool).await.unwrap();
    assert_eq!(
        sakka_db::build_revision::public_pages_ready(&state.pool)
            .await
            .unwrap(),
        ready
    );
}

/// A save whose audit insert fails commits nothing, so while the public site
/// is open it requests no site build: the build would change the public
/// output for a write that did not happen.
#[tokio::test]
async fn a_space_update_whose_audit_insert_fails_requests_no_build() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_spaces(&state).await;
    let admin = admin(&state).await;
    set_public_pages_ready(&state, true).await;
    let requested = state.build_queue.requested();
    sakka_db::test_support::reject_write(&state.pool, "audit_log", "INSERT").await;

    let Err(error) = update(
        State(state.clone()),
        Extension(admin),
        Path("open".into()),
        Json(visibility_change("private")),
    )
    .await
    else {
        panic!("a space save whose audit insert fails answered success");
    };
    assert_eq!(error.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(stored_visibility(&state, "open").await, "public");
    assert_eq!(
        state.build_queue.requested(),
        requested,
        "a space save that committed nothing requested a site build"
    );
}

/// A failed save requests a build while the public site is closed. On
/// PostgreSQL a COMMIT whose reply was lost may have landed and closed the
/// gate, and the handler cannot tell that from a rollback; only a build opens
/// the gate again.
#[tokio::test]
async fn a_failed_space_update_requests_a_build_while_the_public_site_is_closed() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_spaces(&state).await;
    let admin = admin(&state).await;
    set_public_pages_ready(&state, false).await;
    let requested = state.build_queue.requested();
    sakka_db::test_support::reject_write(&state.pool, "audit_log", "INSERT").await;

    let Err(error) = update(
        State(state.clone()),
        Extension(admin),
        Path("open".into()),
        Json(visibility_change("private")),
    )
    .await
    else {
        panic!("a space save whose audit insert fails answered success");
    };
    assert_eq!(error.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        state.build_queue.requested(),
        requested + 1,
        "a failed space save left the public site closed with no build requested"
    );
}

#[tokio::test]
async fn making_a_public_space_private_closes_the_public_output_gate() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_spaces(&state).await;
    let admin = admin(&state).await;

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

    // Hold background publication so this checks the state at the API
    // response, before the next generation can activate.
    let _writer = crate::publication::BuildGeneration::begin(&state.output_dir).unwrap();
    for (visibility, expected_ready) in [("public", true), ("private", false)] {
        let _ = update(
            State(state.clone()),
            Extension(admin.clone()),
            Path("open".into()),
            Json(visibility_change(visibility)),
        )
        .await
        .unwrap();
        assert_eq!(
            sakka_db::build_revision::public_pages_ready(&state.pool)
                .await
                .unwrap(),
            expected_ready,
            "gate state after changing the space to {visibility}"
        );
    }
}

#[tokio::test]
async fn space_create_accepts_only_the_three_values() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let admin = admin(&state).await;

    for (n, value) in REFUSED.into_iter().enumerate() {
        let name = format!("refused-{n}");
        let Err(error) = create(
            State(state.clone()),
            Extension(admin.clone()),
            creation_headers(&state.pool, admin.id).await,
            Json(new_space(&name, Some(value))),
        )
        .await
        else {
            panic!("create accepted visibility {value:?}");
        };
        assert_eq!(error.0, StatusCode::BAD_REQUEST, "{value:?}");
        assert_eq!(
            error.1,
            "Space visibility must be public, unlisted or private"
        );
        assert!(
            !sakka_db::spaces::exists(&state.pool, &name).await.unwrap(),
            "create stored a space with visibility {value:?}"
        );
    }
    for value in ["public", "unlisted", "private"] {
        let Json(info) = create(
            State(state.clone()),
            Extension(admin.clone()),
            creation_headers(&state.pool, admin.id).await,
            Json(new_space(value, Some(value))),
        )
        .await
        .unwrap();
        assert_eq!(info.visibility.as_str(), value);
        assert_eq!(stored_visibility(&state, value).await, value);
    }
    let Json(info) = create(
        State(state.clone()),
        Extension(admin.clone()),
        creation_headers(&state.pool, admin.id).await,
        Json(new_space("unset", None)),
    )
    .await
    .unwrap();
    assert_eq!(info.visibility.as_str(), "public");
}

#[tokio::test]
async fn space_update_accepts_only_the_three_values() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let admin = admin(&state).await;
    let Json(kept) = create(
        State(state.clone()),
        Extension(admin.clone()),
        creation_headers(&state.pool, admin.id).await,
        Json(new_space("kept", Some("private"))),
    )
    .await
    .unwrap();
    assert_eq!(kept.visibility.as_str(), "private");

    for value in REFUSED {
        let Err(error) = update(
            State(state.clone()),
            Extension(admin.clone()),
            Path("kept".into()),
            Json(visibility_change(value)),
        )
        .await
        else {
            panic!("update accepted visibility {value:?}");
        };
        assert_eq!(error.0, StatusCode::BAD_REQUEST, "{value:?}");
        assert_eq!(
            error.1,
            "Space visibility must be public, unlisted or private"
        );
        assert_eq!(stored_visibility(&state, "kept").await, "private");
    }
    for value in ["public", "unlisted", "private"] {
        let Json(info) = update(
            State(state.clone()),
            Extension(admin.clone()),
            Path("kept".into()),
            Json(visibility_change(value)),
        )
        .await
        .unwrap();
        assert_eq!(info.visibility.as_str(), value);
        assert_eq!(stored_visibility(&state, "kept").await, value);
    }
}

/// The settings surface already checks the value against its manifest.
#[tokio::test]
async fn space_settings_accept_only_the_three_values() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let admin = admin(&state).await;
    let Json(kept) = create(
        State(state.clone()),
        Extension(admin.clone()),
        creation_headers(&state.pool, admin.id).await,
        Json(new_space("kept", Some("private"))),
    )
    .await
    .unwrap();
    assert_eq!(kept.visibility.as_str(), "private");
    let patch = |value: &str| {
        let mut body = serde_json::Map::new();
        body.insert("visibility".into(), serde_json::json!(value));
        Json(body)
    };

    for value in REFUSED {
        let Err(error) = crate::api::settings_scoped::patch_space_settings(
            State(state.clone()),
            Extension(admin.clone()),
            Path("kept".into()),
            patch(value),
        )
        .await
        else {
            panic!("settings accepted visibility {value:?}");
        };
        assert_eq!(error.0, StatusCode::BAD_REQUEST, "{value:?}");
        assert_eq!(stored_visibility(&state, "kept").await, "private");
    }
    for value in ["public", "unlisted", "private"] {
        let _response = crate::api::settings_scoped::patch_space_settings(
            State(state.clone()),
            Extension(admin.clone()),
            Path("kept".into()),
            patch(value),
        )
        .await
        .unwrap();
        assert_eq!(stored_visibility(&state, "kept").await, value);
    }
}
