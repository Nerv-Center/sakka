//! Locations the renderer rejects are refused on every write and stay readable once stored.
use super::*;
use sakka_content::navigation::routes::portable_key;
fn at(slug: &str) -> PostLocation {
    PostLocation {
        space: "news".into(),
        category: "articles".into(),
        slug: slug.into(),
    }
}
fn refused_slugs() -> Vec<String> {
    vec!["s".repeat(252), "a:b".into(), "CON".into()]
}
async fn heads(p: &crate::Pool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM post_document_heads")
        .fetch_one(p)
        .await
        .unwrap()
}
/// A row saved before these names were refused, written without any current save path.
async fn stored_at(p: &crate::Pool, a: &crate::test_support::TestWriter, slug: &str) -> String {
    let post = uuid::Uuid::new_v4().to_string();
    let mut tx = crate::begin_write(p).await.unwrap();
    sqlx::query(crate::sq("INSERT INTO post_document_heads(post_id,space,category,slug,owner_id,draft_revision,revision_counter,created_at,category_key,slug_key) VALUES($1,'news','articles',$2,$3,1,1,0,$4,$5)"))
        .bind(&post).bind(slug).bind(a.user_id).bind(portable_key("articles")).bind(portable_key(slug)).execute(&mut **tx).await.unwrap();
    sqlx::query(crate::sq("INSERT INTO post_document_revisions(post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) VALUES($1,1,'news','articles',$2,$3,$4,$5,0)"))
        .bind(&post).bind(slug).bind(RAW).bind(storage::hash(RAW.as_bytes())).bind(a.user_id).execute(&mut **tx).await.unwrap();
    tx.commit().await.unwrap();
    post
}
#[tokio::test]
async fn location_create_refuses_names_the_renderer_rejects() {
    let (p, a) = fixture().await;
    for slug in refused_slugs() {
        let mut r = request();
        r.slug = Some(slug.clone());
        let result = create_document(&p, a.grant(), r).await;
        assert!(
            matches!(result, Err(DocumentError::Invalid(_))),
            "{slug}: {result:?}"
        );
    }
    assert_eq!(heads(&p).await, 0);
    let mut r = request();
    r.slug = Some("s".repeat(251));
    create_document(&p, a.grant(), r).await.unwrap();
    cleanup(p).await;
}
#[tokio::test]
async fn location_move_refuses_names_the_renderer_rejects() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), request()).await.unwrap();
    for slug in refused_slugs() {
        let result = move_document(&p, a.grant(), &first.post_id, "1", at(&slug)).await;
        assert!(
            matches!(result, Err(DocumentError::Invalid(_))),
            "{slug}: {result:?}"
        );
    }
    assert_eq!(
        get_document(&p, &a.reader(), &first.post_id).await.unwrap(),
        first,
        "A refused move leaves the head unchanged"
    );
    let moved = move_document(&p, a.grant(), &first.post_id, "1", at(&"s".repeat(251)))
        .await
        .unwrap();
    assert_eq!(moved.location.slug.len(), 251);
    cleanup(p).await;
}
#[tokio::test]
async fn location_adoption_refusal_leaves_the_post_legacy() {
    let (p, a) = fixture().await;
    let fm = sakka_content::content::frontmatter::parse_frontmatter(RAW)
        .unwrap()
        .0;
    for slug in refused_slugs() {
        crate::posts::upsert(
            &p,
            &crate::posts::row_from_fm(
                "news",
                "articles",
                &slug,
                &fm,
                std::path::Path::new("missing"),
                Some(a.user_id),
            ),
        )
        .await
        .unwrap();
        assert!(matches!(
            check_legacy_access(&p, &a.reader(), &at(&slug)).await,
            Err(DocumentError::Invalid(_))
        ));
        assert!(matches!(
            adopt_legacy_post(&p, a.grant(), &at(&slug), RAW, chrono::Utc::now()).await,
            Err(DocumentError::Invalid(_))
        ));
        assert_eq!(
            crate::posts::find_title(&p, "news", "articles", &slug)
                .await
                .unwrap()
                .as_deref(),
            Some("Original")
        );
    }
    assert_eq!(heads(&p).await, 0);
    cleanup(p).await;
}
#[tokio::test]
async fn location_save_and_proposal_cannot_add_a_revision_at_a_stored_bad_name() {
    let (p, a) = fixture().await;
    for slug in refused_slugs() {
        let post = stored_at(&p, &a, &slug).await;
        let state = get_document(&p, &a.reader(), &post).await.unwrap();
        let mut edited = state.document.clone();
        edited.body = "Edited".into();
        assert!(matches!(
            save_document(&p, a.grant(), &post, "1", edited, None).await,
            Err(DocumentError::Invalid(_))
        ));
        let external = RAW.replace("Original", "External");
        let mut tx = crate::content_references::begin_write(&p).await.unwrap();
        crate::post_documents::proposals::observe_in(&mut tx, &post, &state.location, &external)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let source_hash = storage::hash(external.as_bytes());
        assert!(matches!(
            accept_external_proposal(&p, a.grant(), &post, &source_hash, "1").await,
            Err(DocumentError::Invalid(_))
        ));
        assert_eq!(history(&p, &a.reader(), &post).await.unwrap().len(), 1);
        sqlx::query("DELETE FROM post_document_external_proposals")
            .execute(&p)
            .await
            .unwrap();
    }
    cleanup(p).await;
}
#[tokio::test]
async fn location_restore_cannot_reactivate_a_tombstone_at_a_stored_bad_name() {
    let (p, a) = fixture().await;
    let post = stored_at(&p, &a, "a:b").await;
    tombstone_document(&p, a.grant(), &post, "1").await.unwrap();
    assert!(matches!(
        restore_revision(&p, a.grant(), &post, "1", "1").await,
        Err(DocumentError::Invalid(_))
    ));
    assert!(matches!(
        get_document(&p, &a.reader(), &post).await,
        Err(DocumentError::Missing)
    ));
    cleanup(p).await;
}
#[tokio::test]
async fn location_stored_bad_name_stays_readable_and_can_move_out() {
    let (p, a) = fixture().await;
    let post = stored_at(&p, &a, "a:b").await;
    let found = find_by_location(&p, &a.reader(), &at("a:b"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.post_id, post);
    assert!(matches!(
        select_source(&p, &a.reader(), &at("a:b")).await.unwrap(),
        SourceSelection::Saved(_)
    ));
    assert_eq!(
        retained_source_locations(&p, &a.reader(), &post)
            .await
            .unwrap(),
        vec![at("a:b")]
    );
    let moved = move_document(&p, a.grant(), &post, "1", at("fixed"))
        .await
        .unwrap();
    assert_eq!(moved.location, at("fixed"));
    cleanup(p).await;
}
