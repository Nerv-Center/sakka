//! Public handlers read frozen source even when a managed filesystem copy changes.
use super::*;
#[tokio::test]
async fn managed_public_reads_use_frozen_baseline_not_external_private_source() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, _) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "managed-reader",
        sakka_db::users::Role::User,
    )
    .await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, uid, "news", "author").await;
    create_post_on_disk(tmp.path(), "news", "general", "original");
    create_post_in_db(&state.pool, "news", "general", "original", uid).await;
    let path = tmp.path().join("content/news/general/original.typ");
    let raw = std::fs::read_to_string(&path).unwrap();
    let a = sakka_db::test_support::writer(&state.pool, uid).await;
    let location = sakka_db::post_documents::PostLocation {
        space: "news".into(),
        category: "general".into(),
        slug: "original".into(),
    };
    let adopted = sakka_db::test_support::post_from_file(&state.pool, a.grant(), &location, &raw)
        .await
        .unwrap();
    let mut draft = adopted.document.clone();
    draft.metadata.title = "PRIVATE DRAFT".into();
    draft.body = "PRIVATE CSV".into();
    sakka_db::post_documents::save_document(
        &state.pool,
        a.grant(),
        &adopted.post_id,
        "1",
        draft,
        None,
    )
    .await
    .unwrap();
    std::fs::write(
        &path,
        raw.replace("Test Post", "PRIVATE EXTERNAL")
            .replace("= Test", "PRIVATE BYTES"),
    )
    .unwrap();
    let Json(full) = read_one(
        State(state.clone()),
        Path(("news".into(), "general".into(), "original".into())),
        HeaderMap::new(),
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        Query(PostAccessQuery { token: None }),
    )
    .await
    .unwrap();
    assert_eq!(full.info.title, "Test Post");
    assert_eq!(full.body, "= Test");
    let Json(posts) = list(
        State(state.clone()),
        Path(("news".into(), "general".into())),
        HeaderMap::new(),
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
    )
    .await
    .unwrap();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].title, "Test Post");
    std::fs::remove_file(&path).unwrap();
    let Json(full) = read_one(
        State(state.clone()),
        Path(("news".into(), "general".into(), "original".into())),
        HeaderMap::new(),
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        Query(PostAccessQuery { token: None }),
    )
    .await
    .unwrap();
    assert_eq!(full.info.title, "Test Post");
}

#[path = "managed_aliases.rs"]
mod aliases;

#[path = "managed_catalog.rs"]
mod catalog;
