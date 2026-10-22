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

    let Json(spaces) = list(State(state), HeaderMap::new()).await.unwrap();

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
async fn space_create_accepts_only_the_three_values() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let admin = admin(&state).await;

    for (n, value) in REFUSED.into_iter().enumerate() {
        let name = format!("refused-{n}");
        let Err(error) = create(
            State(state.clone()),
            Extension(admin.clone()),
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
