use super::*;

#[tokio::test]
async fn first_start_restores_editable_exports_and_restart_preserves_private_edits() {
    use sakka_content::{
        navigation::{
            ContentKey,
            identity::{ContentKind, ReferenceAddress, SpacePageExport},
        },
        space_page::{SpacePageDraft, SpacePageSnapshot},
    };
    let tmp = tempfile::tempdir().unwrap();
    let content = tmp.path().join("content");
    std::fs::create_dir_all(content.join("game/_pages")).unwrap();
    let pool = sakka_db::test_support::pool().await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('game','Game')")
        .execute(&pool)
        .await
        .unwrap();
    db::content_references::backfill(&pool).await.unwrap();
    let owner = ContentKey::new();
    let key = ContentKey::new();
    let export = SpacePageExport {
        version: 1,
        page: SpacePageSnapshot {
            key: key.clone(),
            space: "game".into(),
            revision: 2,
            draft: SpacePageDraft::blank("Cast", "cast"),
        },
        references: vec![
            ReferenceAddress {
                key: owner.clone(),
                kind: ContentKind::Space,
                owner_key: None,
                category: String::new(),
                slug: "game".into(),
            },
            ReferenceAddress {
                key: key.clone(),
                kind: ContentKind::Page,
                owner_key: Some(owner),
                category: String::new(),
                slug: "cast".into(),
            },
        ],
    };
    std::fs::write(
        content.join(format!("game/_pages/{}.json", key.as_str())),
        serde_json::to_vec(&export).unwrap(),
    )
    .unwrap();
    restore_owned_exports(&pool, &content).await.unwrap();
    let restored = db::space_pages::get(&pool, "game", key.as_str())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(restored.published_revision, Some(2));
    sakka_db::test_support::space_write(&pool, "game")
        .await
        .save_space_page(
            key.as_str(),
            &SpacePageDraft::blank("Private change", "cast"),
            2,
        )
        .await
        .unwrap()
        .unwrap();
    restore_owned_exports(&pool, &content).await.unwrap();
    assert_eq!(
        db::space_pages::get(&pool, "game", key.as_str())
            .await
            .unwrap()
            .unwrap()
            .draft
            .title,
        "Private change"
    );
}

#[tokio::test]
async fn a_space_slug_the_build_rejects_does_not_stop_the_restore() {
    use sakka_content::{
        navigation::{
            ContentKey,
            identity::{ContentKind, ReferenceAddress, SpacePageExport},
        },
        space_page::{SpacePageDraft, SpacePageSnapshot},
    };
    let tmp = tempfile::tempdir().unwrap();
    let content = tmp.path().join("content");
    std::fs::create_dir_all(content.join("game/_pages")).unwrap();
    let pool = sakka_db::test_support::pool().await;
    let long = "a".repeat(135);
    for slug in ["game", long.as_str()] {
        sqlx::query(sakka_db::sq(
            "INSERT INTO spaces(slug,name) VALUES($1,'Game')",
        ))
        .bind(slug)
        .execute(&pool)
        .await
        .unwrap();
    }
    db::content_references::backfill(&pool).await.unwrap();
    let owner = ContentKey::new();
    let key = ContentKey::new();
    let export = SpacePageExport {
        version: 1,
        page: SpacePageSnapshot {
            key: key.clone(),
            space: "game".into(),
            revision: 2,
            draft: SpacePageDraft::blank("Cast", "cast"),
        },
        references: vec![
            ReferenceAddress {
                key: owner.clone(),
                kind: ContentKind::Space,
                owner_key: None,
                category: String::new(),
                slug: "game".into(),
            },
            ReferenceAddress {
                key: key.clone(),
                kind: ContentKind::Page,
                owner_key: Some(owner),
                category: String::new(),
                slug: "cast".into(),
            },
        ],
    };
    std::fs::write(
        content.join(format!("game/_pages/{}.json", key.as_str())),
        serde_json::to_vec(&export).unwrap(),
    )
    .unwrap();
    let logs = crate::log_capture::LogCapture::start();
    restore_owned_exports(&pool, &content).await.unwrap();
    let logs = logs.text();
    let restored = db::space_pages::get(&pool, "game", key.as_str())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(restored.published_revision, Some(2));
    assert!(
        logs.contains("WARN") && logs.contains(&long),
        "the skipped space is logged: {logs}"
    );
}

/// A published menu that links to a post whose stored slug breaks the
/// identifier rule is exported with that post's stored address. A first
/// start restores the menu with the link, as the site database had it, and
/// warns that the link goes to an address left out of the site.
#[tokio::test]
async fn a_menu_link_to_a_left_out_post_is_restored_with_a_warning() {
    use sakka_content::navigation::{
        ContentKey, Destination, NavigationDraft, NavigationItem, NavigationSnapshot,
        SpaceSelector,
        identity::{ContentKind, NavigationExport, ReferenceAddress},
    };
    let tmp = tempfile::tempdir().unwrap();
    let content = tmp.path().join("content");
    std::fs::create_dir_all(content.join("game/news")).unwrap();
    let pool = sakka_db::test_support::pool().await;
    sqlx::query(
        "INSERT INTO spaces(slug,name,space_type,visibility) VALUES('game','Game','blog','public')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let long = "a".repeat(135);
    sakka_db::posts::upsert(
        &pool,
        &sakka_db::posts::PostRow {
            space: "game".into(),
            category: "news".into(),
            slug: long.clone(),
            title: "Launch".into(),
            date: "2026-01-01".into(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: sakka_content::content::post_visibility::PostVisibility::Public,
            publish_at: None,
            content_type: "post".into(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".into(),
            license: None,
            cover: None,
            file_mtime: 0,
            author_id: None,
        },
    )
    .await
    .unwrap();
    db::content_references::backfill(&pool).await.unwrap();
    let owner = ContentKey::new();
    let post = ContentKey::new();
    let draft = NavigationDraft {
        menus: [(
            "header".into(),
            vec![NavigationItem {
                id: "launch".into(),
                label: "Launch".into(),
                target: Destination::Post {
                    scope: SpaceSelector::ThisSpace {},
                    key: post.clone(),
                },
                section_id: None,
                new_tab: false,
                icon: None,
            }],
        )]
        .into(),
        ..Default::default()
    };
    let export = NavigationExport {
        version: 1,
        navigation: NavigationSnapshot {
            space: "game".into(),
            draft: draft.clone(),
            revision: 3,
        },
        references: vec![
            ReferenceAddress {
                key: owner.clone(),
                kind: ContentKind::Space,
                owner_key: None,
                category: String::new(),
                slug: "game".into(),
            },
            ReferenceAddress {
                key: post,
                kind: ContentKind::Post,
                owner_key: Some(owner),
                category: "news".into(),
                slug: long.clone(),
            },
        ],
    };
    std::fs::write(
        content.join("game/_navigation.json"),
        serde_json::to_vec(&export).unwrap(),
    )
    .unwrap();

    let logs = crate::log_capture::LogCapture::start();
    restore_owned_exports(&pool, &content).await.unwrap();
    let logs = logs.text();
    let restored: String =
        sqlx::query_scalar("SELECT published_json FROM space_navigation WHERE space_slug='game'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let restored: serde_json::Value = serde_json::from_str(&restored).unwrap();
    assert_eq!(
        restored,
        serde_json::to_value(&draft).unwrap(),
        "the menu is restored with its link"
    );
    assert!(
        logs.contains("WARN") && logs.contains(&format!("game/news/{long}")),
        "the link to the left-out post is logged: {logs}"
    );
}

/// Exports written before links into private spaces were left out of them can
/// hold one. The server starts, restores the menu without the link, and the
/// warning names the menu and the label but not the private space.
#[tokio::test]
async fn links_into_private_spaces_are_not_restored_and_the_warning_does_not_name_the_space() {
    let tmp = tempfile::tempdir().unwrap();
    let content = tmp.path().join("content");
    std::fs::create_dir_all(content.join("game")).unwrap();
    let pool = sakka_db::test_support::pool().await;
    let long = "s".repeat(135);
    let spaces = [
        ("game", "public"),
        ("vault-7f3a", "private"),
        (long.as_str(), "private"),
    ];
    for (slug, visibility) in spaces {
        sqlx::query(sakka_db::sq(
            "INSERT INTO spaces(slug,name,visibility) VALUES($1,'Quiet archive',$2)",
        ))
        .bind(slug)
        .bind(visibility)
        .execute(&pool)
        .await
        .unwrap();
    }
    db::content_references::backfill(&pool).await.unwrap();
    let keys = spaces.map(|_| sakka_content::navigation::ContentKey::new());
    let item = |id: &str, label: &str, key: &sakka_content::navigation::ContentKey| {
        serde_json::json!({"id": id, "label": label,
            "target": {"kind": "portal", "scope": {"kind": "space", "key": key}}})
    };
    let kept = item("game", "Games", &keys[0]);
    let references: Vec<_> = spaces
        .iter()
        .zip(&keys)
        .map(|((slug, _), key)| {
            serde_json::json!({"key": key, "kind": "space", "owner_key": null,
                "category": "", "slug": slug})
        })
        .collect();
    let export = serde_json::json!({
        "version": 1,
        "navigation": {"space": "game", "revision": 3, "draft": {"version": 1, "menus": {
            "header": [&kept, item("notes", "Old notes", &keys[1]), item("plans", "Plans", &keys[2])],
        }}},
        "references": references,
    });
    std::fs::write(content.join("game/_navigation.json"), export.to_string()).unwrap();

    let logs = crate::log_capture::LogCapture::start();
    restore_owned_exports(&pool, &content).await.unwrap();
    let logs = logs.text();
    let restored: String =
        sqlx::query_scalar("SELECT published_json FROM space_navigation WHERE space_slug='game'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let restored: serde_json::Value = serde_json::from_str(&restored).unwrap();
    assert_eq!(restored["menus"]["header"][0]["label"], "Games");
    assert_eq!(restored["menus"]["header"].as_array().unwrap().len(), 1);
    assert!(
        logs.contains(
            "2 links or post lists led into private spaces; those parts were not restored: \
             \"Old notes\" in header menu of game, \"Plans\" in header menu of game. \
             Add them again when the spaces are public."
        ),
        "{logs}"
    );
    // Another warning names the space whose slug breaks the identifier rule,
    // because its own exports are not restored.
    for private in [
        "vault-7f3a",
        "Quiet archive",
        keys[1].as_str(),
        keys[2].as_str(),
    ] {
        assert!(!logs.contains(private), "{private}: {logs}");
    }
}
