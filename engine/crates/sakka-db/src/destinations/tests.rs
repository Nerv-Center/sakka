use super::*;
use crate::test_support::{cleanup, pool, seed};
use sakka_content::space_page::SpacePageDraft;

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
        crate::space_pages::create(
            &pool,
            &slug,
            &SpacePageDraft::blank("登場人物", "characters"),
        )
        .await
        .unwrap();
    }
    for n in 0..125 {
        crate::space_pages::create(
            &pool,
            "circle-0",
            &SpacePageDraft::blank(&format!("作品 {n}"), &format!("work-{n}")),
        )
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
        crate::space_pages::create(
            &pool,
            "game",
            &SpacePageDraft::blank(&format!("Page {n}"), &format!("page-{n}")),
        )
        .await
        .unwrap();
    }
    crate::space_pages::create(
        &pool,
        "other",
        &SpacePageDraft::blank("Secret draft", "secret"),
    )
    .await
    .unwrap();
    let first = search(
        &pool,
        &owner.key,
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
