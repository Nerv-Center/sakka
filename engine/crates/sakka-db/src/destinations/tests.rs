use super::*;
use crate::test_support::{cleanup, pool, seed, space_write};
use sakka_content::space_page::SpacePageDraft;

/// A signed-in viewer who wrote none of the seeded posts.
const VIEWER: i64 = 0;

#[tokio::test]
async fn hundreds_of_microsites_keep_pages_and_catalogues_owner_scoped_and_bounded() {
    let pool = pool().await;
    for n in 0..301 {
        let slug = format!("circle-{n}");
        sqlx::query(crate::sq(
            "INSERT INTO spaces(slug,name,visibility) VALUES($1,$2,'public')",
        ))
        .bind(&slug)
        .bind(format!("東方 Circle {n}"))
        .execute(&pool)
        .await
        .unwrap();
        space_write(&pool, &slug)
            .await
            .create_space_page(&SpacePageDraft::blank("登場人物", "characters"))
            .await
            .unwrap();
    }
    for n in 0..125 {
        space_write(&pool, "circle-0")
            .await
            .create_space_page(&SpacePageDraft::blank(
                &format!("作品 {n}"),
                &format!("work-{n}"),
            ))
            .await
            .unwrap();
    }
    let first = crate::space_pages::list(&pool, "circle-0", "", None, 25, 0)
        .await
        .unwrap();
    let second = crate::space_pages::list(&pool, "circle-0", "", None, 25, 25)
        .await
        .unwrap();
    assert_eq!(first.total, 126);
    assert_eq!((first.items.len(), second.items.len()), (25, 25));
    assert!(
        second
            .items
            .iter()
            .all(|item| !first.items.iter().any(|old| old.key == item.key))
    );
    assert_eq!(
        crate::space_pages::list(&pool, "circle-0", "", None, 1000, 0)
            .await
            .unwrap()
            .items
            .len(),
        100
    );
    assert_eq!(
        crate::space_pages::list(&pool, "circle-1", "登場人物", None, 25, 0)
            .await
            .unwrap()
            .total,
        1
    );
    let owner = crate::content_references::at_address(&pool, "space", "", "", "circle-0")
        .await
        .unwrap()
        .unwrap();
    let foreign = crate::content_references::at_address(&pool, "space", "", "", "circle-1")
        .await
        .unwrap()
        .unwrap();
    let spaces = search(
        &pool,
        &owner.key,
        VIEWER,
        Search {
            selected_owner: "",
            kind: "space",
            query: "東方",
            cursor: "",
            key: "",
            limit: 1000,
        },
    )
    .await
    .unwrap();
    assert_eq!(spaces.len(), 101);
    let local = search(
        &pool,
        &owner.key,
        VIEWER,
        Search {
            selected_owner: &owner.key,
            kind: "page",
            query: "",
            cursor: "",
            key: "",
            limit: 26,
        },
    )
    .await
    .unwrap();
    assert_eq!(local.len(), 26);
    assert!(local.iter().all(|item| item.owner_slug == "circle-0"));
    let other = search(
        &pool,
        &owner.key,
        VIEWER,
        Search {
            selected_owner: &foreign.key,
            kind: "page",
            query: "",
            cursor: "",
            key: "",
            limit: 26,
        },
    )
    .await
    .unwrap();
    assert!(
        other.is_empty(),
        "Unpublished foreign pages must remain undisclosed at scale"
    );
    cleanup(pool).await;
}

/// Another space's destination search must not disclose an unlisted post's
/// title or URL. Unlisted posts remain readable by direct link only.
#[tokio::test]
async fn foreign_posts_are_offered_only_when_listed() {
    let pool = pool().await;
    seed(&pool).await;
    for (slug, stored) in [
        ("public", "public"),
        ("unlisted", "unlisted"),
        ("private", "private"),
        ("empty", ""),
        ("capitalised", "Private"),
        ("members", "members"),
    ] {
        crate::posts::upsert(
            &pool,
            &crate::posts::PostRow {
                space: "other".into(),
                category: "general".into(),
                slug: slug.into(),
                title: slug.into(),
                date: "2026-01-01".into(),
                summary: None,
                draft: false,
                sticky: false,
                visibility: Default::default(),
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
        sqlx::query(crate::sq(
            "UPDATE posts SET visibility = $1 WHERE slug = $2",
        ))
        .bind(stored)
        .bind(slug)
        .execute(&pool)
        .await
        .unwrap();
    }
    let owner = crate::content_references::at_address(&pool, "space", "", "", "game")
        .await
        .unwrap()
        .unwrap();
    let other = crate::content_references::at_address(&pool, "space", "", "", "other")
        .await
        .unwrap()
        .unwrap();

    let mut offered: Vec<String> = search(
        &pool,
        &owner.key,
        VIEWER,
        Search {
            selected_owner: &other.key,
            kind: "post",
            query: "",
            cursor: "",
            key: "",
            limit: 26,
        },
    )
    .await
    .unwrap()
    .into_iter()
    .map(|row| row.slug)
    .collect();
    offered.sort();
    assert_eq!(offered, ["public"]);
    let own: Vec<String> = search(
        &pool,
        &other.key,
        VIEWER,
        Search {
            selected_owner: &other.key,
            kind: "post",
            query: "",
            cursor: "",
            key: "",
            limit: 26,
        },
    )
    .await
    .unwrap()
    .into_iter()
    .map(|row| row.slug)
    .collect();
    assert!(own.contains(&"unlisted".to_string()));
    cleanup(pool).await;
}

#[tokio::test]
async fn catalogue_is_bounded_and_never_discloses_foreign_draft_titles() {
    let pool = pool().await;
    seed(&pool).await;
    let owner = crate::content_references::at_address(&pool, "space", "", "", "game")
        .await
        .unwrap()
        .unwrap();
    let other = crate::content_references::at_address(&pool, "space", "", "", "other")
        .await
        .unwrap()
        .unwrap();
    for n in 0..27 {
        space_write(&pool, "game")
            .await
            .create_space_page(&SpacePageDraft::blank(
                &format!("Page {n}"),
                &format!("page-{n}"),
            ))
            .await
            .unwrap();
    }
    space_write(&pool, "other")
        .await
        .create_space_page(&SpacePageDraft::blank("Secret draft", "secret"))
        .await
        .unwrap();
    let first = search(
        &pool,
        &owner.key,
        VIEWER,
        Search {
            selected_owner: &owner.key,
            kind: "page",
            query: "",
            cursor: "",
            key: "",
            limit: 26,
        },
    )
    .await
    .unwrap();
    assert_eq!(first.len(), 26);
    assert!(first.iter().all(|r| r.published == 0));
    let rest = search(
        &pool,
        &owner.key,
        VIEWER,
        Search {
            selected_owner: &owner.key,
            kind: "page",
            query: "",
            cursor: &first[25].key,
            key: "",
            limit: 26,
        },
    )
    .await
    .unwrap();
    assert_eq!(rest.len(), 1);
    assert!(
        search(
            &pool,
            &owner.key,
            VIEWER,
            Search {
                selected_owner: &other.key,
                kind: "page",
                query: "",
                cursor: "",
                key: "",
                limit: 26
            }
        )
        .await
        .unwrap()
        .is_empty()
    );
    assert!(
        search(
            &pool,
            &owner.key,
            VIEWER,
            Search {
                selected_owner: &owner.key,
                kind: "page",
                query: "%' OR 1=1 --",
                cursor: "",
                key: "",
                limit: 26
            }
        )
        .await
        .unwrap()
        .is_empty()
    );
    cleanup(pool).await;
}

/// The picker in a space offers only the posts its viewer may read: another
/// author's draft or scheduled post, or a private post, stays out.
#[tokio::test]
async fn own_space_offers_only_posts_the_viewer_may_read() {
    let pool = pool().await;
    seed(&pool).await;
    let author = crate::users::create(&pool, "picker-author", "$2b$hash", crate::users::Role::User)
        .await
        .unwrap();
    let viewer = crate::users::create(&pool, "picker-viewer", "$2b$hash", crate::users::Role::User)
        .await
        .unwrap();
    for (slug, draft, visibility, publish_at) in [
        ("published", false, "public", None),
        ("draft", true, "public", None),
        ("scheduled", false, "public", Some("2999-01-01T00:00:00Z")),
        ("private", false, "private", None),
    ] {
        crate::posts::upsert(
            &pool,
            &crate::posts::PostRow {
                space: "game".into(),
                category: "general".into(),
                slug: slug.into(),
                title: slug.into(),
                date: "2026-01-01".into(),
                summary: None,
                draft,
                sticky: false,
                visibility: Default::default(),
                publish_at: publish_at.map(str::to_owned),
                content_type: "post".into(),
                parent_category: None,
                parent_slug: None,
                tags: "[]".into(),
                file_mtime: 1,
                author_id: Some(author),
                license: None,
                cover: None,
            },
        )
        .await
        .unwrap();
        sqlx::query(crate::sq(
            "UPDATE posts SET visibility = $1 WHERE slug = $2",
        ))
        .bind(visibility)
        .bind(slug)
        .execute(&pool)
        .await
        .unwrap();
    }
    let owner = crate::content_references::at_address(&pool, "space", "", "", "game")
        .await
        .unwrap()
        .unwrap();
    let offered = |viewer: i64| {
        let pool = pool.clone();
        let owner = owner.key.clone();
        async move {
            let mut slugs: Vec<String> = search(
                &pool,
                &owner,
                viewer,
                Search {
                    selected_owner: &owner,
                    kind: "post",
                    query: "",
                    cursor: "",
                    key: "",
                    limit: 26,
                },
            )
            .await
            .unwrap()
            .into_iter()
            .map(|row| row.slug)
            .collect();
            slugs.sort();
            slugs
        }
    };
    assert_eq!(offered(viewer).await, ["published"]);
    assert_eq!(
        offered(author).await,
        ["draft", "private", "published", "scheduled"]
    );
    cleanup(pool).await;
}
