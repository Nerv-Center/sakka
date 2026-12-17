use super::*;

#[tokio::test]
async fn activated_owned_exports_roll_back_when_recovery_commit_fails() {
    let tmp = tempfile::tempdir().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let (op, snapshots) = prepare(tmp.path(), &pool).await;
    let generation = BuildGeneration::begin(&tmp.path().join("public")).unwrap();
    publications::start(&pool, &op.id, generation.id())
        .await
        .unwrap();
    sakka_db::space_exports::capture(&pool, generation.id(), &snapshots)
        .await
        .unwrap();
    std::fs::write(generation.path().join("index.html"), "Accepted page").unwrap();
    generation.publish().unwrap();
    let next = BuildGeneration::begin(&tmp.path().join("public")).unwrap();
    crate::mutation_store::test_support::fail_file_commits(&pool).await;
    let result = reconcile(&pool, &next, tmp.path(), &mut Vec::new()).await;
    let mirror = tmp.path().join(format!(
        "content/game/_pages/{}.json",
        snapshots.pages[0].key.as_str()
    ));
    assert!(
        !mirror.exists(),
        "failed recovery commit retained an uncommitted source mirror"
    );
    assert!(result.is_err());
    assert_eq!(
        publications::get(&pool, &op.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "building"
    );
    sqlx::query("INSERT INTO fs_http_parent VALUES (999)")
        .execute(&pool)
        .await
        .unwrap();
    reconcile(&pool, &next, tmp.path(), &mut Vec::new())
        .await
        .unwrap();
    assert!(mirror.exists());
}
use sakka_content::{
    navigation::identity::{NavigationExport, OwnedSnapshots, SpacePageExport},
    space_page::SpacePageDraft,
};

async fn prepare(project: &std::path::Path, pool: &sakka_db::Pool) -> (Operation, OwnedSnapshots) {
    std::fs::create_dir_all(project.join("content/game")).unwrap();
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('game','Game')")
        .execute(pool)
        .await
        .unwrap();
    let page = sakka_db::test_support::space_write(pool, "game")
        .await
        .create_space_page(&SpacePageDraft::blank("Characters", "characters"))
        .await
        .unwrap();
    let op = sakka_db::test_support::space_write(pool, "game")
        .await
        .enqueue_space_page_publication(page.key.as_str(), 1, "first")
        .await
        .unwrap()
        .unwrap();
    let publications::Input::SpacePage(snapshot) = publications::input(pool, &op).await.unwrap()
    else {
        panic!()
    };
    let snapshots = OwnedSnapshots {
        portals: vec![],
        pages: vec![snapshot],
        navigation: vec![],
        references: sakka_db::space_exports::references(pool).await.unwrap(),
    };
    sakka_db::test_support::space_write(pool, "game")
        .await
        .save_space_page(
            page.key.as_str(),
            &SpacePageDraft::blank("New draft", "cast"),
            1,
        )
        .await
        .unwrap()
        .unwrap();
    (op, snapshots)
}

#[tokio::test]
async fn activated_owned_page_exports_captured_revision_and_recovers_after_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let (op, snapshots) = prepare(tmp.path(), &pool).await;
    let generation = BuildGeneration::begin(&tmp.path().join("public")).unwrap();
    publications::start(&pool, &op.id, generation.id())
        .await
        .unwrap();
    sakka_db::space_exports::capture(&pool, generation.id(), &snapshots)
        .await
        .unwrap();
    std::fs::write(generation.path().join("index.html"), "Accepted page").unwrap();
    generation.publish().unwrap();
    let next = BuildGeneration::begin(&tmp.path().join("public")).unwrap();
    reconcile(&pool, &next, tmp.path(), &mut Vec::new())
        .await
        .unwrap();
    let export: SpacePageExport = serde_json::from_slice(
        &std::fs::read(tmp.path().join(format!(
            "content/game/_pages/{}.json",
            snapshots.pages[0].key.as_str()
        )))
        .unwrap(),
    )
    .unwrap();
    assert_eq!(export.page.draft.title, "Characters");
    assert_eq!(export.page.draft.slug, "characters");
    assert_eq!(
        sakka_db::space_pages::get(&pool, "game", export.page.key.as_str())
            .await
            .unwrap()
            .unwrap()
            .draft
            .title,
        "New draft"
    );
    reconcile(&pool, &next, tmp.path(), &mut Vec::new())
        .await
        .unwrap();
    assert_eq!(
        publications::get(&pool, &op.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "succeeded"
    );
}

#[tokio::test]
async fn owned_export_conflict_is_recoverable_and_never_overwrites_user_file() {
    let tmp = tempfile::tempdir().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let (op, snapshots) = prepare(tmp.path(), &pool).await;
    let destination = tmp.path().join(format!(
        "content/game/_pages/{}.json",
        snapshots.pages[0].key.as_str()
    ));
    std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
    std::fs::write(&destination, "user data").unwrap();
    let generation = BuildGeneration::begin(&tmp.path().join("public")).unwrap();
    publications::start(&pool, &op.id, generation.id())
        .await
        .unwrap();
    sakka_db::space_exports::capture(&pool, generation.id(), &snapshots)
        .await
        .unwrap();
    std::fs::write(generation.path().join("index.html"), "Accepted page").unwrap();
    generation.publish().unwrap();
    let next = BuildGeneration::begin(&tmp.path().join("public")).unwrap();
    assert!(
        reconcile(&pool, &next, tmp.path(), &mut Vec::new())
            .await
            .is_err()
    );
    assert_eq!(std::fs::read_to_string(&destination).unwrap(), "user data");
    assert_eq!(
        publications::get(&pool, &op.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "building"
    );
    std::fs::remove_file(destination).unwrap();
    reconcile(&pool, &next, tmp.path(), &mut Vec::new())
        .await
        .unwrap();
    assert_eq!(
        publications::get(&pool, &op.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "succeeded"
    );
}

#[tokio::test]
async fn exports_follow_owner_renames_but_reject_a_different_owner_key() {
    use sakka_content::navigation::{NavigationDraft, NavigationSnapshot, identity::ContentKind};
    let tmp = tempfile::tempdir().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let (_, mut snapshots) = prepare(tmp.path(), &pool).await;
    snapshots
        .portals
        .push(sakka_content::space_portal::PortalSnapshot {
            space: "game".into(),
            revision: 1,
            draft: sakka_content::space_portal::SpacePortalDraft {
                document: PageDocument::default(),
            },
        });
    snapshots.navigation.push(NavigationSnapshot {
        space: "game".into(),
        revision: 1,
        draft: NavigationDraft::default(),
    });
    owned_exports::finalize_snapshot(tmp.path(), &snapshots).unwrap();
    std::fs::rename(
        tmp.path().join("content/game"),
        tmp.path().join("content/renamed"),
    )
    .unwrap();
    snapshots.pages[0].space = "renamed".into();
    snapshots.portals[0].space = "renamed".into();
    snapshots.navigation[0].space = "renamed".into();
    snapshots
        .references
        .iter_mut()
        .find(|r| r.kind == ContentKind::Space)
        .unwrap()
        .slug = "renamed".into();
    let mut foreign = snapshots.clone();
    foreign
        .references
        .iter_mut()
        .find(|r| r.kind == ContentKind::Space)
        .unwrap()
        .key = uuid::Uuid::new_v4().to_string().try_into().unwrap();
    assert!(owned_exports::validate(tmp.path(), &foreign).is_err());
    owned_exports::finalize_snapshot(tmp.path(), &snapshots).unwrap();
    let portal: sakka_content::navigation::identity::PortalExport = serde_json::from_slice(
        &std::fs::read(tmp.path().join("content/renamed/_portal.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(portal.portal.space, "renamed");
    owned_exports::validate(tmp.path(), &snapshots).unwrap();
}

#[tokio::test]
async fn portal_receipt_recovers_the_captured_reference_metadata() {
    use sakka_content::navigation::identity::{ContentKind, PortalExport};
    let tmp = tempfile::tempdir().unwrap();
    let pool = sakka_db::test_support::pool().await;
    std::fs::create_dir_all(tmp.path().join("content/news")).unwrap();
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
        .execute(&pool)
        .await
        .unwrap();
    let op = portal_request(&pool, "& {color:red}", 0, "receipt").await;
    let publications::Input::SpacePortal(portal) = publications::input(&pool, &op).await.unwrap()
    else {
        panic!()
    };
    let snapshots = OwnedSnapshots {
        portals: vec![portal],
        references: sakka_db::space_exports::references(&pool).await.unwrap(),
        ..Default::default()
    };
    let later = sakka_content::space_portal::SpacePortalDraft {
        document: PageDocument {
            css: "& {color:blue}".into(),
            ..Default::default()
        },
    };
    sakka_db::test_support::space_write(&pool, "news")
        .await
        .save_portal(&later, 1)
        .await
        .unwrap()
        .unwrap();
    let stage = BuildGeneration::begin(&tmp.path().join("public")).unwrap();
    publications::start(&pool, &op.id, stage.id())
        .await
        .unwrap();
    sakka_db::space_exports::capture(&pool, stage.id(), &snapshots)
        .await
        .unwrap();
    std::fs::write(stage.path().join("index.html"), "Captured").unwrap();
    stage.publish().unwrap();
    let next = BuildGeneration::begin(&tmp.path().join("public")).unwrap();
    reconcile(&pool, &next, tmp.path(), &mut Vec::new())
        .await
        .unwrap();
    let export: PortalExport = serde_json::from_slice(
        &std::fs::read(tmp.path().join("content/news/_portal.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(export.portal.revision, 1);
    assert_eq!(export.portal.draft.document.css, "& {color:red}");
    assert!(
        export
            .references
            .iter()
            .any(|r| r.kind == ContentKind::Space && r.slug == "news")
    );
    assert_eq!(
        sakka_db::space_portals::get(&pool, "news")
            .await
            .unwrap()
            .unwrap()
            .draft
            .document
            .css,
        "& {color:blue}"
    );
    assert_eq!(
        publications::get(&pool, &op.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "succeeded"
    );
}

/// Push a published header menu that links to a post the build leaves out
/// because its slug breaks the identifier rule. Returns that post's reference,
/// which the caller adds to the snapshot's references.
fn menu_to_a_left_out_post(
    snapshots: &mut OwnedSnapshots,
) -> sakka_content::navigation::identity::ReferenceAddress {
    use sakka_content::navigation::{
        ContentKey, Destination, NavigationDraft, NavigationItem, NavigationSnapshot,
        SpaceSelector,
        identity::{ContentKind, ReferenceAddress},
    };
    let owner = snapshots
        .references
        .iter()
        .find(|r| r.kind == ContentKind::Space && r.slug == "game")
        .unwrap()
        .key
        .clone();
    let post = ReferenceAddress {
        key: ContentKey::new(),
        kind: ContentKind::Post,
        owner_key: Some(owner),
        category: "news".into(),
        slug: "a".repeat(135),
    };
    snapshots.navigation.push(NavigationSnapshot {
        space: "game".into(),
        revision: 1,
        draft: NavigationDraft {
            menus: [(
                "header".into(),
                vec![NavigationItem {
                    id: "launch".into(),
                    label: "Launch".into(),
                    target: Destination::Post {
                        scope: SpaceSelector::ThisSpace {},
                        key: post.key.clone(),
                    },
                    section_id: None,
                    new_tab: false,
                    icon: None,
                }],
            )]
            .into(),
            ..Default::default()
        },
    });
    post
}

fn navigation_export(project: &std::path::Path) -> NavigationExport {
    serde_json::from_slice(&std::fs::read(project.join("content/game/_navigation.json")).unwrap())
        .unwrap()
}

#[tokio::test]
async fn a_menu_linking_to_left_out_content_exports_its_reference() {
    let tmp = tempfile::tempdir().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let (_, mut snapshots) = prepare(tmp.path(), &pool).await;
    let post = menu_to_a_left_out_post(&mut snapshots);

    // A link to a key that no reference names is still an error.
    let error = owned_exports::validate(tmp.path(), &snapshots).unwrap_err();
    assert_eq!(error.to_string(), "Exported destination is unavailable");

    snapshots.references.push(post.clone());
    owned_exports::finalize_snapshot(tmp.path(), &snapshots).unwrap();
    let export = navigation_export(tmp.path());
    assert_eq!(export.navigation.draft.menus["header"][0].label, "Launch");
    assert!(export.references.contains(&post));

    // The reader used by builds without a database takes it back as written.
    let read = sakka_content::content::graph::ContentGraph::read_owned_exports(
        &tmp.path().join("content"),
        &["game".to_owned()],
    )
    .unwrap();
    assert!(read.references.contains(&post));
}

#[tokio::test]
async fn recovery_writes_a_menu_export_that_links_to_left_out_content() {
    let tmp = tempfile::tempdir().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let (op, mut snapshots) = prepare(tmp.path(), &pool).await;
    let post = menu_to_a_left_out_post(&mut snapshots);
    snapshots.references.push(post.clone());
    let generation = BuildGeneration::begin(&tmp.path().join("public")).unwrap();
    publications::start(&pool, &op.id, generation.id())
        .await
        .unwrap();
    sakka_db::space_exports::capture(&pool, generation.id(), &snapshots)
        .await
        .unwrap();
    std::fs::write(generation.path().join("index.html"), "Accepted page").unwrap();
    generation.publish().unwrap();
    let next = BuildGeneration::begin(&tmp.path().join("public")).unwrap();
    reconcile(&pool, &next, tmp.path(), &mut Vec::new())
        .await
        .unwrap();
    assert!(navigation_export(tmp.path()).references.contains(&post));
    assert_eq!(
        publications::get(&pool, &op.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "succeeded"
    );
}
