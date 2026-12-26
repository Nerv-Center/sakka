//! Management post pagination must cover every readable row.

use super::*;

#[tokio::test]
async fn list_in_space_paginates_after_excluding_hidden_posts() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "docs").await;
    let author = sakka_db::users::create(
        &state.pool,
        "pagination-author",
        "hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let viewer = sakka_db::users::create(
        &state.pool,
        "pagination-viewer",
        "hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    create_post_in_db(&state.pool, "docs", "general", "hidden-draft", author).await;
    create_post_in_db(&state.pool, "docs", "general", "listed", author).await;
    sqlx::query(sakka_db::sq(
        "UPDATE posts SET date = '2099-01-01', draft = TRUE
         WHERE space = 'docs' AND slug = 'hidden-draft'",
    ))
    .execute(&state.pool)
    .await
    .unwrap();
    let user = AuthUser {
        id: viewer,
        username: "pagination-viewer".into(),
        role: "user".into(),
    };
    let page = |offset| {
        list_in_space(
            State(state.clone()),
            Extension(user.clone()),
            Path("docs".into()),
            Query(PaginationParams {
                limit: Some(1),
                offset: Some(offset),
            }),
            Query(InventoryFilter::default()),
        )
    };
    let Json(first) = page(0).await.unwrap();
    assert_eq!(
        first.len(),
        1,
        "a hidden first row must not create an empty page"
    );
    assert_eq!(first[0].info.slug, "listed");
    let Json(second) = page(1).await.unwrap();
    assert!(second.is_empty(), "hidden rows must not affect offsets");
}

#[tokio::test]
async fn list_readable_reaches_posts_beyond_first_500_in_a_space() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "docs").await;
    let user_id = sakka_db::users::create(
        &state.pool,
        "deep-pager",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();

    for index in 0..501 {
        create_post_in_db(
            &state.pool,
            "docs",
            "general",
            &format!("post-{index:03}"),
            user_id,
        )
        .await;
    }

    let user = AuthUser {
        id: user_id,
        username: "deep-pager".into(),
        role: "user".into(),
    };
    let Json(first_page) = list_readable(
        State(state.clone()),
        Extension(user.clone()),
        Query(PaginationParams {
            limit: Some(500),
            offset: Some(0),
        }),
        Query(InventoryFilter::default()),
    )
    .await
    .unwrap();
    assert_eq!(first_page.len(), 500);

    let Json(last_page) = list_readable(
        State(state),
        Extension(user),
        Query(PaginationParams {
            limit: Some(500),
            offset: Some(500),
        }),
        Query(InventoryFilter::default()),
    )
    .await
    .unwrap();
    assert_eq!(
        last_page.len(),
        1,
        "the 501st readable post must remain reachable through pagination"
    );
}

#[tokio::test]
async fn list_readable_applies_access_before_global_date_pagination() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let mut user_ids = Vec::new();
    for name in ["feed-reader", "feed-author"] {
        user_ids.push(
            sakka_db::users::create(
                &state.pool,
                name,
                "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
                sakka_db::users::Role::User,
            )
            .await
            .unwrap(),
        );
    }
    let (reader, author) = (user_ids[0], user_ids[1]);
    for (space, visibility, member) in [
        ("public-a", "public", false),
        ("public-b", "public", false),
        ("private-member", "private", true),
        ("private-outside", "private", false),
        ("unlisted-member", "unlisted", true),
        ("unlisted-outside", "unlisted", false),
    ] {
        create_public_space_in_db(&state.pool, space).await;
        sqlx::query(sakka_db::sq(
            "UPDATE spaces SET visibility=$1 WHERE slug=$2",
        ))
        .bind(visibility)
        .bind(space)
        .execute(&state.pool)
        .await
        .unwrap();
        if member {
            sakka_db::permissions::set(&state.pool, reader, space, "reader")
                .await
                .unwrap();
        }
    }

    for (space, slug, date, owner, draft, visibility, shared) in [
        (
            "public-a",
            "malformed-date",
            "zzzzzzzzzz",
            author,
            false,
            "public",
            false,
        ),
        (
            "public-a",
            "old-public",
            "2026-01-01",
            author,
            false,
            "public",
            false,
        ),
        (
            "public-b",
            "offset-public",
            "2026-01-02T00:30:00+02:00",
            author,
            false,
            "unlisted",
            false,
        ),
        (
            "public-a",
            "own-draft",
            "2026-01-02T00:00:00Z",
            reader,
            true,
            "public",
            false,
        ),
        (
            "public-a",
            "own-private",
            "2026-01-02T00:00:00.000000001Z",
            reader,
            false,
            "private",
            false,
        ),
        (
            "public-b",
            "shared-draft",
            "2026-01-03",
            author,
            true,
            "public",
            true,
        ),
        (
            "public-b",
            "shared-private",
            "2026-01-04",
            author,
            false,
            "private",
            true,
        ),
        (
            "private-member",
            "private-member-post",
            "2026-01-05",
            author,
            false,
            "public",
            false,
        ),
        (
            "unlisted-member",
            "unlisted-member-post",
            "2026-01-06",
            author,
            false,
            "public",
            false,
        ),
        (
            "public-a",
            "hidden-draft",
            "2026-01-09",
            author,
            true,
            "public",
            false,
        ),
        (
            "public-b",
            "hidden-private",
            "2026-01-10",
            author,
            false,
            "private",
            false,
        ),
        (
            "private-outside",
            "outside-own-draft",
            "2026-01-11",
            reader,
            true,
            "public",
            false,
        ),
        (
            "unlisted-outside",
            "outside-shared-draft",
            "2026-01-12",
            author,
            true,
            "public",
            true,
        ),
    ] {
        sakka_db::posts::upsert(
            &state.pool,
            &sakka_db::posts::PostRow {
                space: space.into(),
                category: "general".into(),
                slug: slug.into(),
                title: slug.into(),
                date: date.into(),
                summary: None,
                draft,
                sticky: false,
                visibility: PostVisibility::parse(visibility).expect("test visibility"),
                publish_at: None,
                content_type: "post".into(),
                parent_category: None,
                parent_slug: None,
                tags: "[]".into(),
                file_mtime: 0,
                author_id: Some(owner),
                license: None,
                cover: None,
            },
        )
        .await
        .unwrap();
        if shared {
            // The published-private row models a stale draft share. It must
            // not make that post discoverable in the management feed.
            sakka_db::post_shares::add(&state.pool, space, "general", slug, reader)
                .await
                .unwrap();
        }
    }

    // A system admin still needs space membership, authorship or a draft share.
    let user = AuthUser {
        id: reader,
        username: "feed-reader".into(),
        role: "admin".into(),
    };
    let mut slugs = Vec::new();
    for offset in [0, 3, 6, 9] {
        let Json(page) = list_readable(
            State(state.clone()),
            Extension(user.clone()),
            Query(PaginationParams {
                limit: Some(3),
                offset: Some(offset),
            }),
            Query(InventoryFilter::default()),
        )
        .await
        .unwrap();
        slugs.extend(page.into_iter().map(|post| post.info.slug));
    }
    assert_eq!(
        slugs,
        [
            "unlisted-member-post",
            "private-member-post",
            "shared-draft",
            "own-private",
            "own-draft",
            "old-public",
            "malformed-date",
        ],
        "access filtering precedes paging and dates compare UTC instants with nanosecond precision"
    );
}
