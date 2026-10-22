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

/// One space per entry of [`STORED`], each holding one published public post.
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
                tags: "[]".into(),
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
async fn anonymous_post_feed_leaves_out_spaces_that_need_a_role() {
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

    let mut spaces: Vec<String> = posts.into_iter().map(|post| post.space).collect();
    spaces.sort();
    assert_eq!(spaces, ["hidden", "open"]);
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
