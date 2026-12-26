use super::*;
use crate::test_support::{cleanup, pool};
use sakka_content::content::source_envelope::SourceEnvelope;

const RAW: &str = "---\ntitle = \"Original\"\ndate = \"2026-10-27\"\n---\nBody\n";

async fn fixture() -> (Pool, crate::test_support::TestWriter, PostLocation) {
    let pool = pool().await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
        .execute(&pool)
        .await
        .unwrap();
    let owner = crate::users::create(&pool, "source-owner", "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&pool, owner, "news", "author")
        .await
        .unwrap();
    let location = PostLocation {
        space: "news".into(),
        category: "general".into(),
        slug: "raw".into(),
    };
    let actor = crate::test_support::writer(&pool, owner).await;
    (pool, actor, location)
}

async fn seed_legacy(pool: &Pool, actor: &crate::test_support::TestWriter) {
    let frontmatter = sakka_content::content::frontmatter::parse_frontmatter(RAW)
        .unwrap()
        .0;
    crate::posts::upsert(
        pool,
        &crate::posts::row_from_fm(
            "news",
            "general",
            "raw",
            &frontmatter,
            std::path::Path::new("unused"),
            Some(actor.user_id),
        ),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn legacy_owner_is_fresh_and_unknown_owner_requires_admin() {
    let (pool, owner, location) = fixture().await;
    seed_legacy(&pool, &owner).await;
    let other = crate::users::create(&pool, "source-other", "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&pool, other, "news", "space-admin")
        .await
        .unwrap();
    assert!(matches!(
        select_source(&pool, &DocumentReader::new(other), &location).await,
        Err(DocumentError::Denied)
    ));
    match select_source(&pool, &owner.reader(), &location)
        .await
        .unwrap()
    {
        SourceSelection::Legacy(guard) => guard.finish().await.unwrap(),
        SourceSelection::Saved(_) => panic!("legacy address resolved to saved source"),
    }
    sqlx::query(
        "UPDATE posts SET author_id=NULL WHERE space='news' AND category='general' AND slug='raw'",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert!(matches!(
        select_source(&pool, &owner.reader(), &location).await,
        Err(DocumentError::Denied)
    ));
    crate::posts::delete(&pool, "news", "general", "raw")
        .await
        .unwrap();
    assert!(matches!(
        select_source(&pool, &owner.reader(), &location).await,
        Err(DocumentError::Denied)
    ));
    let admin = crate::users::create(&pool, "source-admin", "test", crate::users::Role::Admin)
        .await
        .unwrap();
    crate::permissions::set(&pool, admin, "news", "author")
        .await
        .unwrap();
    match select_source(&pool, &DocumentReader::new(admin), &location)
        .await
        .unwrap()
    {
        SourceSelection::Legacy(guard) => guard.finish().await.unwrap(),
        SourceSelection::Saved(_) => panic!("unindexed address resolved to saved source"),
    }
    cleanup(pool).await;
}

#[tokio::test]
async fn legacy_read_guard_blocks_address_deletion_until_bytes_are_read() {
    let (pool, owner, location) = fixture().await;
    seed_legacy(&pool, &owner).await;
    let guard = match select_source(&pool, &owner.reader(), &location)
        .await
        .unwrap()
    {
        SourceSelection::Legacy(guard) => guard,
        SourceSelection::Saved(_) => panic!("expected legacy guard"),
    };
    let writer_pool = pool.clone();
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let writer = tokio::spawn(async move {
        let _ = started_tx.send(());
        crate::posts::delete(&writer_pool, "news", "general", "raw").await
    });
    started_rx.await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(
        !writer.is_finished(),
        "delete escaped the source read guard"
    );
    guard.finish().await.unwrap();
    tokio::time::timeout(crate::test_support::HANG_LIMIT, writer)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    cleanup(pool).await;
}

#[tokio::test]
async fn managed_address_returns_canonical_saved_source() {
    let (pool, owner, location) = fixture().await;
    let envelope = SourceEnvelope::parse(RAW.into()).unwrap();
    let state = create_document(
        &pool,
        owner.grant(),
        CreateDocumentRequest {
            mode: crate::post_documents::SaveMode {
                kind: crate::post_documents::SaveKind::Explicit,
                edit_session: None,
                schedule_version: None,
            },
            space: location.space.clone(),
            category: location.category.clone(),
            slug: Some(location.slug.clone()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document: envelope.draft(),
        },
    )
    .await
    .unwrap();
    assert_eq!(state.draft_revision, "1");
    match select_source(&pool, &owner.reader(), &location)
        .await
        .unwrap()
    {
        SourceSelection::Saved(bytes) => assert_eq!(bytes, RAW.as_bytes()),
        SourceSelection::Legacy(_) => panic!("managed address read mutable source"),
    }
    cleanup(pool).await;
}

#[tokio::test]
async fn portable_alias_of_managed_address_reads_saved_bytes() {
    let (pool, owner, mut location) = fixture().await;
    let envelope = SourceEnvelope::parse(RAW.into()).unwrap();
    location.slug = "Raw".into();
    create_document(
        &pool,
        owner.grant(),
        CreateDocumentRequest {
            mode: crate::post_documents::SaveMode {
                kind: crate::post_documents::SaveKind::Explicit,
                edit_session: None,
                schedule_version: None,
            },
            space: location.space.clone(),
            category: location.category.clone(),
            slug: Some(location.slug.clone()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document: envelope.draft(),
        },
    )
    .await
    .unwrap();
    location.slug = "raw".into();
    match select_source(&pool, &owner.reader(), &location)
        .await
        .unwrap()
    {
        SourceSelection::Saved(bytes) => assert_eq!(bytes, RAW.as_bytes()),
        SourceSelection::Legacy(_) => panic!("portable alias read mutable mirror"),
    }
    cleanup(pool).await;
}

async fn queue_clock(pool: &Pool) -> i64 {
    sqlx::query_scalar(crate::sq(
        "SELECT last_created_at FROM publication_queue_state WHERE id=1",
    ))
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A source download only reads. It holds address mutations off while the
/// caller reads the file but leaves the publication queue clock unchanged.
#[tokio::test]
async fn reading_a_source_leaves_the_publication_queue_clock_unchanged() {
    let (pool, owner, location) = fixture().await;
    seed_legacy(&pool, &owner).await;
    let before = queue_clock(&pool).await;
    match select_source(&pool, &owner.reader(), &location)
        .await
        .unwrap()
    {
        SourceSelection::Legacy(guard) => guard.finish().await.unwrap(),
        SourceSelection::Saved(_) => panic!("expected legacy guard"),
    }
    assert_eq!(queue_clock(&pool).await, before);
    cleanup(pool).await;
}
