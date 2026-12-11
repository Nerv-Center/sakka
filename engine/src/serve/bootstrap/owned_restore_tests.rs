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
