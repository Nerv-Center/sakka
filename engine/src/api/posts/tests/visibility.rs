//! Post visibility through the post API: only public posts are listed, public
//! and unlisted posts are readable without a grant, a stored visibility that
//! is empty or not public, unlisted or private counts as private, and create
//! and update accept only those three values.

use super::*;
use axum::http::StatusCode;

const PASSWORD_HASH: &str = "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234";

/// The three visibilities next to values a hand-edited file or an older
/// editor save can hold.
const WRITTEN: [(&str, &str); 6] = [
    ("public", "public"),
    ("unlisted", "unlisted"),
    ("private", "private"),
    ("empty", ""),
    ("capitalised", "Private"),
    ("members", "members"),
];

fn write_post(project: &std::path::Path, slug: &str, visibility: &str) {
    let dir = project.join("content/blog/general");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{slug}.typ")),
        format!(
            "---\ntitle = \"{slug}\"\ndate = \"2026-01-01\"\nvisibility = \"{visibility}\"\n---\n= {slug}"
        ),
    )
    .unwrap();
}

/// A public space holding one post file per entry of [`WRITTEN`].
async fn space_with_every_visibility(tmp: &TempDir) -> Arc<AppState> {
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "blog").await;
    for (slug, visibility) in WRITTEN {
        write_post(tmp.path(), slug, visibility);
    }
    state
}

/// Each slug's anonymous read result, `OK` or the error status.
async fn anonymous_reads<F, Fut>(read: F) -> Vec<(&'static str, StatusCode)>
where
    F: Fn(&'static str) -> Fut,
    Fut: std::future::Future<Output = Result<(), ApiError>>,
{
    let mut statuses = Vec::new();
    for (slug, _) in WRITTEN {
        let status = match read(slug).await {
            Ok(()) => StatusCode::OK,
            Err(error) => error.0,
        };
        statuses.push((slug, status));
    }
    statuses
}

const ANONYMOUS_ACCESS: [(&str, StatusCode); 6] = [
    ("public", StatusCode::OK),
    ("unlisted", StatusCode::OK),
    ("private", StatusCode::NOT_FOUND),
    ("empty", StatusCode::NOT_FOUND),
    ("capitalised", StatusCode::NOT_FOUND),
    ("members", StatusCode::NOT_FOUND),
];

#[tokio::test]
async fn category_list_shows_only_public_posts() {
    let tmp = TempDir::new().unwrap();
    let state = space_with_every_visibility(&tmp).await;

    let Json(posts) = list(
        State(state),
        Path(("blog".into(), "general".into())),
        HeaderMap::new(),
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
    )
    .await
    .unwrap();

    let slugs: Vec<&str> = posts.iter().map(|post| post.slug.as_str()).collect();
    assert_eq!(slugs, ["public"]);
}

#[tokio::test]
async fn reading_a_post_without_a_grant_needs_public_or_unlisted() {
    let tmp = TempDir::new().unwrap();
    let state = space_with_every_visibility(&tmp).await;

    let statuses = anonymous_reads(|slug| {
        let state = state.clone();
        async move {
            read_one(
                State(state),
                Path(("blog".into(), "general".into(), slug.into())),
                HeaderMap::new(),
                crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
                Query(PostAccessQuery::default()),
            )
            .await
            .map(|_| ())
        }
    })
    .await;
    assert_eq!(statuses, ANONYMOUS_ACCESS);
}

#[tokio::test]
async fn reading_contributors_needs_the_same_access_as_the_post() {
    let tmp = TempDir::new().unwrap();
    let state = space_with_every_visibility(&tmp).await;

    let statuses = anonymous_reads(|slug| {
        let state = state.clone();
        async move {
            crate::api::post_contributors_handler::list_with(
                state,
                Path(("blog".into(), "general".into(), slug.into())),
                HeaderMap::new(),
                crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
                Query(PostAccessQuery::default()),
            )
            .await
            .map(|_| ())
        }
    })
    .await;
    assert_eq!(statuses, ANONYMOUS_ACCESS);
}

/// The space's management list reads the post index; a reader with no grant
/// discovers only listed public posts.
#[tokio::test]
async fn space_post_list_requires_a_grant_to_discover_unlisted_posts() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "blog").await;
    let author = sakka_db::users::create(
        &state.pool,
        "author",
        PASSWORD_HASH,
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let reader = sakka_db::users::create(
        &state.pool,
        "reader",
        PASSWORD_HASH,
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    for (slug, stored) in WRITTEN {
        create_post_in_db(&state.pool, "blog", "general", slug, author).await;
        sqlx::query(sakka_db::sq(
            "UPDATE posts SET visibility = $1 WHERE slug = $2",
        ))
        .bind(stored)
        .bind(slug)
        .execute(&state.pool)
        .await
        .unwrap();
    }

    let Json(posts) = list_in_space(
        State(state),
        Extension(AuthUser {
            id: reader,
            username: "reader".into(),
            role: "user".into(),
        }),
        Path("blog".into()),
        Query(PaginationParams {
            limit: None,
            offset: None,
        }),
        Query(InventoryFilter::default()),
    )
    .await
    .unwrap();

    let mut slugs: Vec<String> = posts.into_iter().map(|post| post.info.slug).collect();
    slugs.sort();
    assert_eq!(slugs, ["public"]);
}

/// A post saved with an empty visibility loads in the editor as private.
#[tokio::test]
async fn single_post_api_reports_an_empty_visibility_as_private() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "blog").await;
    write_post(tmp.path(), "empty", "");
    let viewer = sakka_db::users::create(
        &state.pool,
        "viewer",
        PASSWORD_HASH,
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    create_post_in_db(&state.pool, "blog", "general", "empty", viewer).await;
    let bit = sakka_db::post_access::ensure_bit_index(&state.pool, "blog", "general", "empty")
        .await
        .unwrap();
    sakka_db::post_access::grant(&state.pool, viewer, bit)
        .await
        .unwrap();
    let session = "visibility-viewer-session";
    sakka_db::sessions::create(&state.pool, session, viewer, 3600)
        .await
        .unwrap();
    state
        .session_cache
        .insert(
            auth::sha256_hex(session),
            AuthUser {
                id: viewer,
                username: "viewer".into(),
                role: "user".into(),
            },
        )
        .await;
    let mut headers = HeaderMap::new();
    headers.insert(
        "authorization",
        format!("Bearer {session}").parse().unwrap(),
    );

    let Json(post) = read_one(
        State(state),
        Path(("blog".into(), "general".into(), "empty".into())),
        headers,
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        Query(PostAccessQuery::default()),
    )
    .await
    .unwrap();

    assert_eq!(post.info.visibility.as_str(), "private");
}

/// Saving a post that was stored with an empty visibility writes `private`
/// to the file and the index, and the response says so.
#[tokio::test]
async fn editing_a_post_with_an_empty_visibility_saves_it_as_private() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "blog").await;
    let author = sakka_db::users::create(
        &state.pool,
        "author",
        PASSWORD_HASH,
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&state.pool, author, "blog", "author")
        .await
        .unwrap();
    write_post(tmp.path(), "empty", "");
    create_post_in_db(&state.pool, "blog", "general", "empty", author).await;

    let Json(info) = update(
        State(state.clone()),
        Extension(AuthUser {
            id: author,
            username: "author".into(),
            role: "user".into(),
        }),
        Path(("blog".into(), "general".into(), "empty".into())),
        Json(UpdatePost {
            title: Some("Renamed".into()),
            ..Default::default()
        }),
    )
    .await
    .unwrap();

    assert_eq!(info.visibility.as_str(), "private");
    let saved = std::fs::read_to_string(tmp.path().join("content/blog/general/empty.typ")).unwrap();
    assert!(saved.contains("visibility = \"private\""), "{saved}");
    let indexed = sakka_db::posts::find_post_metadata(&state.pool, "blog", "general", "empty")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(indexed.visibility.as_str(), "private");
}

/// Values a request can send that are not exactly public, unlisted or private.
const REFUSED: [&str; 4] = ["", "members", "Private", " public"];

/// An author with write access to the public `blog` space.
async fn blog_author(state: &AppState) -> AuthUser {
    let id = sakka_db::users::create(
        &state.pool,
        "author",
        PASSWORD_HASH,
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&state.pool, id, "blog", "author")
        .await
        .unwrap();
    AuthUser {
        id,
        username: "author".into(),
        role: "user".into(),
    }
}

fn new_post(slug: &str, visibility: &str) -> CreatePost {
    CreatePost {
        title: slug.into(),
        slug: Some(slug.into()),
        body: "= Body".into(),
        visibility: Some(visibility.into()),
        ..Default::default()
    }
}

#[tokio::test]
async fn making_a_public_post_private_closes_the_public_output_gate() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "blog").await;
    let author = blog_author(&state).await;
    write_post(tmp.path(), "private-later", "public");
    create_post_in_db(&state.pool, "blog", "general", "private-later", author.id).await;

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

    // Hold the publication writer while updates queue their builds, so this
    // checks the state at each API response rather than after a fast rebuild.
    let _writer = crate::publication::BuildGeneration::begin(&state.output_dir).unwrap();
    for (payload, expected_ready) in [
        (
            UpdatePost {
                title: Some("Still public".into()),
                ..Default::default()
            },
            true,
        ),
        (
            UpdatePost {
                visibility: Some("private".into()),
                ..Default::default()
            },
            false,
        ),
    ] {
        let _ = update(
            State(state.clone()),
            Extension(author.clone()),
            Path(("blog".into(), "general".into(), "private-later".into())),
            Json(payload),
        )
        .await
        .unwrap();
        assert_eq!(
            sakka_db::build_revision::public_pages_ready(&state.pool)
                .await
                .unwrap(),
            expected_ready
        );
    }
}

const PASSED: &str = "2020-01-01T00:00:00Z";

/// The author's post `scheduled` in a public blog, whose time has passed. When
/// `blocked`, the author lost access before that time and has it back.
async fn passed_schedule(tmp: &TempDir, blocked: bool) -> (Arc<AppState>, AuthUser) {
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "blog").await;
    let author = blog_author(&state).await;
    write_post(tmp.path(), "scheduled", "public");
    let path = tmp.path().join("content/blog/general/scheduled.typ");
    let raw = std::fs::read_to_string(&path).unwrap();
    let time = format!("publish_at = \"{PASSED}\"\nvisibility");
    std::fs::write(&path, raw.replace("visibility", &time)).unwrap();
    create_post_in_db(&state.pool, "blog", "general", "scheduled", author.id).await;
    sqlx::query(sakka_db::sq(
        "UPDATE posts SET publish_at=$1, access_lost_at=$2 WHERE slug='scheduled'",
    ))
    .bind(PASSED)
    .bind(blocked.then_some(0_i64))
    .execute(&state.pool)
    .await
    .unwrap();
    (state, author)
}

async fn save_scheduled(state: &Arc<AppState>, author: &AuthUser, payload: UpdatePost) {
    let _ = update(
        State(state.clone()),
        Extension(author.clone()),
        Path(("blog".into(), "general".into(), "scheduled".into())),
        Json(payload),
    )
    .await
    .unwrap();
}

async fn open_public_output_gate(state: &AppState) {
    let revision = sakka_db::build_revision::read(&state.pool).await.unwrap();
    let mut published = sakka_db::build_revision::guard(&state.pool, revision)
        .await
        .unwrap();
    sakka_db::build_revision::mark_published_in(&mut published, revision)
        .await
        .unwrap();
    published.commit().await.unwrap();
}

/// The editor sends the publication time with every save.
#[tokio::test]
async fn a_blocked_schedule_stays_blocked_until_its_time_changes_or_it_is_published() {
    for (publish_at, released) in [("2021-01-01T00:00:00Z", true), ("", true), (PASSED, false)] {
        let tmp = TempDir::new().unwrap();
        let (state, author) = passed_schedule(&tmp, true).await;
        save_scheduled(
            &state,
            &author,
            UpdatePost {
                title: Some("Edited".into()),
                draft: Some(false),
                publish_at: Some(publish_at.into()),
                ..Default::default()
            },
        )
        .await;
        let refused = sakka_db::post_schedules::refused_schedules(&state.pool)
            .await
            .unwrap();
        assert_eq!(refused == Default::default(), released, "{publish_at:?}");
    }
}

/// A blocked post is not on the site, so an edit that hides it takes nothing
/// off the site.
#[tokio::test]
async fn hiding_a_blocked_post_by_an_edit_keeps_the_public_output_gate_open() {
    for blocked in [false, true] {
        for made_private in [false, true] {
            let tmp = TempDir::new().unwrap();
            let (state, author) = passed_schedule(&tmp, blocked).await;
            open_public_output_gate(&state).await;

            let _writer = crate::publication::BuildGeneration::begin(&state.output_dir).unwrap();
            let edit = if made_private {
                UpdatePost {
                    visibility: Some("private".into()),
                    ..Default::default()
                }
            } else {
                UpdatePost {
                    publish_at: Some("2999-01-01T00:00:00Z".into()),
                    ..Default::default()
                }
            };
            save_scheduled(&state, &author, edit).await;
            assert_eq!(
                sakka_db::build_revision::public_pages_ready(&state.pool)
                    .await
                    .unwrap(),
                blocked,
                "blocked: {blocked}, made private: {made_private}"
            );
        }
    }
}

/// A blocked post is not on the site, so taking it away changes no public page.
#[tokio::test]
async fn trashing_or_hiding_a_blocked_post_keeps_the_public_output_gate_open() {
    for blocked in [false, true] {
        for trashed in [false, true] {
            let tmp = TempDir::new().unwrap();
            let (state, author) = passed_schedule(&tmp, blocked).await;
            super::listing::create_space_in_db(&state.pool, "vault", "private").await;
            sakka_db::categories::insert(
                &state.pool,
                &sakka_db::categories::CategoryRow {
                    space: "vault".into(),
                    slug: "general".into(),
                    name: "General".into(),
                    description: None,
                    icon: None,
                    color: None,
                    sort_order: 0,
                },
            )
            .await
            .unwrap();
            std::fs::create_dir_all(tmp.path().join("content/vault/general")).unwrap();
            sakka_db::permissions::set(&state.pool, author.id, "vault", "author")
                .await
                .unwrap();
            open_public_output_gate(&state).await;

            let _writer = crate::publication::BuildGeneration::begin(&state.output_dir).unwrap();
            let headers = current_headers(&state, &author).await;
            let address = Path(("blog".into(), "general".into(), "scheduled".into()));
            if trashed {
                let _ = delete(State(state.clone()), Extension(author), address, headers)
                    .await
                    .unwrap();
            } else {
                let target = serde_json::json!({
                    "target_space": "vault",
                    "target_category": "general"
                });
                let _ = move_post(
                    State(state.clone()),
                    Extension(author),
                    address,
                    headers,
                    Json(serde_json::from_value(target).unwrap()),
                )
                .await
                .unwrap();
            }
            assert_eq!(
                sakka_db::build_revision::public_pages_ready(&state.pool)
                    .await
                    .unwrap(),
                blocked,
                "blocked: {blocked}, trashed: {trashed}"
            );
        }
    }
}

#[tokio::test]
async fn trashing_a_public_post_closes_the_public_output_gate() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "blog").await;
    let author = blog_author(&state).await;
    write_post(tmp.path(), "trash-later", "public");
    create_post_in_db(&state.pool, "blog", "general", "trash-later", author.id).await;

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
    let headers = current_headers(&state, &author).await;
    let Json(result) = delete(
        State(state.clone()),
        Extension(author),
        Path(("blog".into(), "general".into(), "trash-later".into())),
        headers,
    )
    .await
    .unwrap();
    assert_eq!(result.deleted, "trash-later");
    assert!(
        !sakka_db::build_revision::public_pages_ready(&state.pool)
            .await
            .unwrap(),
        "a successful trash response must close old public HTML"
    );
}

#[tokio::test]
async fn moving_a_public_post_into_a_private_space_closes_the_public_output_gate() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "blog").await;
    super::listing::create_space_in_db(&state.pool, "vault", "private").await;
    sakka_db::categories::insert(
        &state.pool,
        &sakka_db::categories::CategoryRow {
            space: "vault".into(),
            slug: "general".into(),
            name: "General".into(),
            description: None,
            icon: None,
            color: None,
            sort_order: 0,
        },
    )
    .await
    .unwrap();
    std::fs::create_dir_all(tmp.path().join("content/vault/general")).unwrap();
    let author = blog_author(&state).await;
    sakka_db::permissions::set(&state.pool, author.id, "vault", "author")
        .await
        .unwrap();
    write_post(tmp.path(), "move-later", "public");
    create_post_in_db(&state.pool, "blog", "general", "move-later", author.id).await;

    let revision = sakka_db::build_revision::read(&state.pool).await.unwrap();
    let mut published = sakka_db::build_revision::guard(&state.pool, revision)
        .await
        .unwrap();
    sakka_db::build_revision::mark_published_in(&mut published, revision)
        .await
        .unwrap();
    published.commit().await.unwrap();

    let _writer = crate::publication::BuildGeneration::begin(&state.output_dir).unwrap();
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(&state.pool, &token, author.id, 3600)
        .await
        .unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(
        axum::http::header::COOKIE,
        format!("sakka_session={token}").parse().unwrap(),
    );
    let _ = move_post(
        State(state.clone()),
        Extension(author),
        Path(("blog".into(), "general".into(), "move-later".into())),
        headers,
        Json(
            serde_json::from_value(serde_json::json!({
                "target_space": "vault",
                "target_category": "general"
            }))
            .unwrap(),
        ),
    )
    .await
    .unwrap();
    assert!(
        !sakka_db::build_revision::public_pages_ready(&state.pool)
            .await
            .unwrap(),
        "moving a public post into a private space must close old public HTML"
    );
}

#[tokio::test]
async fn create_refuses_a_visibility_outside_the_three_values() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "blog").await;
    let author = blog_author(&state).await;
    std::fs::create_dir_all(tmp.path().join("content/blog/general")).unwrap();

    for (n, visibility) in REFUSED.into_iter().enumerate() {
        let slug = format!("refused-{n}");
        let Err(error) = create(
            State(state.clone()),
            Extension(author.clone()),
            Path(("blog".into(), "general".into())),
            Json(new_post(&slug, visibility)),
        )
        .await
        else {
            panic!("create accepted visibility {visibility:?}");
        };
        assert_eq!(error.0, StatusCode::BAD_REQUEST, "{visibility:?}");
        assert_eq!(error.1, "Visibility must be public, unlisted or private");
        assert!(
            !tmp.path()
                .join(format!("content/blog/general/{slug}.typ"))
                .exists(),
            "create wrote a post with visibility {visibility:?}"
        );
    }
    for visibility in ["public", "unlisted", "private"] {
        let Json(info) = create(
            State(state.clone()),
            Extension(author.clone()),
            Path(("blog".into(), "general".into())),
            Json(new_post(visibility, visibility)),
        )
        .await
        .unwrap();
        assert_eq!(info.visibility.as_str(), visibility);
    }
}

#[tokio::test]
async fn update_refuses_a_visibility_outside_the_three_values() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "blog").await;
    let author = blog_author(&state).await;
    write_post(tmp.path(), "kept", "private");
    create_post_in_db(&state.pool, "blog", "general", "kept", author.id).await;
    let file = tmp.path().join("content/blog/general/kept.typ");
    let saved = std::fs::read_to_string(&file).unwrap();

    for visibility in REFUSED {
        let Err(error) = update(
            State(state.clone()),
            Extension(author.clone()),
            Path(("blog".into(), "general".into(), "kept".into())),
            Json(UpdatePost {
                title: Some("Changed".into()),
                visibility: Some(visibility.into()),
                ..Default::default()
            }),
        )
        .await
        else {
            panic!("update accepted visibility {visibility:?}");
        };
        assert_eq!(error.0, StatusCode::BAD_REQUEST, "{visibility:?}");
        assert_eq!(error.1, "Visibility must be public, unlisted or private");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), saved);
    }
    for visibility in ["public", "unlisted", "private"] {
        let Json(info) = update(
            State(state.clone()),
            Extension(author.clone()),
            Path(("blog".into(), "general".into(), "kept".into())),
            Json(UpdatePost {
                visibility: Some(visibility.into()),
                ..Default::default()
            }),
        )
        .await
        .unwrap();
        assert_eq!(info.visibility.as_str(), visibility);
    }
}

/// A space default stored before defaults were checked is read like a stored
/// post visibility: a new post in that space is private.
#[tokio::test]
async fn create_reads_an_unrecognized_space_default_as_private() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "blog").await;
    sqlx::query(sakka_db::sq(
        "UPDATE spaces SET default_visibility = 'members' WHERE slug = 'blog'",
    ))
    .execute(&state.pool)
    .await
    .unwrap();
    let author = blog_author(&state).await;
    std::fs::create_dir_all(tmp.path().join("content/blog/general")).unwrap();

    let Json(info) = create(
        State(state),
        Extension(author),
        Path(("blog".into(), "general".into())),
        Json(CreatePost {
            title: "Inherits".into(),
            body: "= Body".into(),
            ..Default::default()
        }),
    )
    .await
    .unwrap();

    assert_eq!(info.visibility.as_str(), "private");
}
