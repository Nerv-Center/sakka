//! Managed addresses must not be rewritten by disposable legacy indexing.
use super::*;
use tempfile::TempDir;
async fn legacy(p: &crate::Pool, a: &crate::test_support::TestWriter) -> PostDocumentState {
    let fm = sakka_content::content::frontmatter::parse_frontmatter(RAW)
        .unwrap()
        .0;
    crate::posts::upsert(
        p,
        &crate::posts::row_from_fm(
            "news",
            "articles",
            "original",
            &fm,
            std::path::Path::new("missing"),
            Some(a.user_id),
        ),
    )
    .await
    .unwrap();
    check_legacy_access(p, &a.reader(), &request_location())
        .await
        .unwrap();
    crate::test_support::post_from_file(p, a.grant(), &request_location(), RAW)
        .await
        .unwrap()
}
fn request_location() -> PostLocation {
    PostLocation {
        space: "news".into(),
        category: "articles".into(),
        slug: "original".into(),
    }
}
#[tokio::test]
async fn identity_legacy_mutations_cannot_overwrite_or_delete_managed_post() {
    let (p, a) = fixture().await;
    let managed = legacy(&p, &a).await;
    let fm = sakka_content::content::frontmatter::parse_frontmatter(RAW)
        .unwrap()
        .0;
    let row = crate::posts::row_from_fm(
        "news",
        "articles",
        "original",
        &fm,
        std::path::Path::new("missing"),
        None,
    );
    assert!(
        crate::posts::upsert(&p, &row).await.is_err(),
        "legacy upsert admitted managed address"
    );
    assert!(
        crate::posts::delete(&p, "news", "articles", "original")
            .await
            .is_err(),
        "legacy delete admitted managed address"
    );
    assert_eq!(
        get_document(&p, &a.reader(), &managed.post_id)
            .await
            .unwrap(),
        managed
    );
    cleanup(p).await;
}
#[tokio::test]
async fn identity_reindex_keeps_frozen_metadata_and_missing_file_row() {
    let (p, a) = fixture().await;
    let managed = legacy(&p, &a).await;
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("news/articles");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("original.typ"),
        RAW.replace("Original", "PrivateExternal"),
    )
    .unwrap();
    crate::posts::sync_from_dir(&p, tmp.path()).await.unwrap();
    assert_eq!(
        crate::posts::find_title(&p, "news", "articles", "original")
            .await
            .unwrap()
            .as_deref(),
        Some("Original")
    );
    std::fs::remove_file(dir.join("original.typ")).unwrap();
    crate::posts::sync_from_dir(&p, tmp.path()).await.unwrap();
    assert_eq!(
        crate::posts::find_title(&p, "news", "articles", "original")
            .await
            .unwrap()
            .as_deref(),
        Some("Original")
    );
    assert_eq!(
        get_document(&p, &a.reader(), &managed.post_id)
            .await
            .unwrap(),
        managed
    );
    cleanup(p).await;
}

#[tokio::test]
async fn identity_observed_proposals_are_private_and_deduplicated() {
    let (p, a) = fixture().await;
    let managed = legacy(&p, &a).await;
    let external = RAW.replace("Original", "External");
    for _ in 0..2 {
        let mut tx = crate::content_references::begin_write(&p).await.unwrap();
        crate::post_documents::proposals::observe_in(
            &mut tx,
            &managed.post_id,
            &managed.location,
            &external,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT post_id,raw_post FROM post_document_external_proposals")
            .fetch_all(&p)
            .await
            .unwrap();
    assert_eq!(rows, vec![(managed.post_id.clone(), external)]);
    assert_eq!(
        get_document(&p, &a.reader(), &managed.post_id)
            .await
            .unwrap(),
        managed
    );
    cleanup(p).await;
}

#[tokio::test]
async fn identity_category_delete_cannot_orphan_managed_draft_without_file() {
    let (p, a) = fixture().await;
    let managed = create_document(&p, a.grant(), request()).await.unwrap();
    assert!(
        crate::categories::delete(&p, "news", "articles")
            .await
            .is_err()
    );
    assert_eq!(
        get_document(&p, &a.reader(), &managed.post_id)
            .await
            .unwrap(),
        managed
    );
    cleanup(p).await;
}

#[tokio::test]
async fn identity_proposal_accept_requires_current_owner_and_head_then_saves_privately() {
    let (p, a) = fixture().await;
    let managed = legacy(&p, &a).await;
    let external = RAW.replace("Original", "External");
    let mut tx = crate::content_references::begin_write(&p).await.unwrap();
    crate::post_documents::proposals::observe_in(
        &mut tx,
        &managed.post_id,
        &managed.location,
        &external,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let proposals = list_external_proposals(&p, &a.reader(), &managed.post_id)
        .await
        .unwrap();
    assert_eq!(proposals.len(), 1);
    let hash = &proposals[0].source_hash;
    assert_eq!(
        get_external_proposal(&p, &a.reader(), &managed.post_id, hash)
            .await
            .unwrap()
            .raw_post,
        external
    );
    let other = crate::users::create(&p, "proposal-outsider", "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&p, other, "news", "space-admin")
        .await
        .unwrap();
    assert!(matches!(
        list_external_proposals(&p, &DocumentReader::new(other), &managed.post_id).await,
        Err(DocumentError::Denied)
    ));
    assert!(matches!(
        accept_external_proposal(&p, a.grant(), &managed.post_id, hash, "2").await,
        Err(DocumentError::Conflict)
    ));
    let accepted = accept_external_proposal(&p, a.grant(), &managed.post_id, hash, "1")
        .await
        .unwrap();
    assert_eq!(accepted.draft_revision, "2");
    assert_eq!(accepted.document.metadata.title, "External");
    assert_eq!(
        crate::posts::find_title(&p, "news", "articles", "original")
            .await
            .unwrap()
            .as_deref(),
        Some("Original")
    );
    let public = crate::publications::posts::list_published_inputs(&p, None)
        .await
        .unwrap();
    assert!(public.posts[0].envelope.raw().contains("Original"));
    let addressed =
        crate::publications::posts::read_public_inputs(&p, "news", "articles", Some("original"))
            .await
            .unwrap();
    assert_eq!(addressed.posts, public.posts);

    crate::permissions::set(&p, a.user_id, "news", "reader")
        .await
        .unwrap();
    assert!(matches!(
        get_external_proposal(&p, &a.reader(), &managed.post_id, hash).await,
        Err(DocumentError::Denied)
    ));
    cleanup(p).await;
}
#[tokio::test]
async fn identity_observed_proposal_cap_preserves_exact_file_and_all_saved_heads() {
    let (p, a) = fixture().await;
    let managed = legacy(&p, &a).await;
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("news/articles");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("original.typ");
    for n in 0..8 {
        let external = format!("{RAW}External{n}");
        std::fs::write(&path, &external).unwrap();
        let mut tx = crate::content_references::begin_write(&p).await.unwrap();
        crate::post_documents::proposals::observe_in(
            &mut tx,
            &managed.post_id,
            &managed.location,
            &external,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    let excess = format!("{RAW}External UNIQUE ninth");
    std::fs::write(&path, &excess).unwrap();
    let mut tx = crate::content_references::begin_write(&p).await.unwrap();
    assert!(matches!(
        crate::post_documents::proposals::observe_in(
            &mut tx,
            &managed.post_id,
            &managed.location,
            &excess,
        )
        .await,
        Err(DocumentError::Limit)
    ));
    tx.rollback().await.unwrap();
    std::fs::write(dir.join("sibling.typ"), RAW.replace("Original", "Sibling")).unwrap();
    crate::posts::sync_from_dir(&p, tmp.path()).await.unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), excess);
    assert_eq!(
        crate::posts::find_title(&p, "news", "articles", "sibling")
            .await
            .unwrap()
            .as_deref(),
        Some("Sibling")
    );
    assert_eq!(
        list_external_proposals(&p, &a.reader(), &managed.post_id)
            .await
            .unwrap()
            .len(),
        8
    );
    assert_eq!(
        get_document(&p, &a.reader(), &managed.post_id)
            .await
            .unwrap(),
        managed
    );
    cleanup(p).await;
}

#[test]
fn identity_only_a_real_database_error_counts_as_a_database_failure() {
    assert!(DocumentError::from(sqlx::Error::PoolTimedOut).is_database_failure());
    assert!(DocumentError::Storage(sqlx::Error::RowNotFound.into()).is_database_failure());
    for isolated in [
        DocumentError::Limit,
        DocumentError::Invalid("Refused".into()),
        DocumentError::Storage(anyhow::anyhow!("Stored source hash mismatch")),
        DocumentError::from(sqlx::Error::Protocol("Refused".into())),
    ] {
        assert!(!isolated.is_database_failure(), "{isolated}");
    }
}
/// Sync once with `bytes` as the managed source. A legacy sibling must still index and
/// the file must stay exact.
async fn sync_keeps_going_past(bytes: &[u8]) {
    let (p, a) = fixture().await;
    let managed = legacy(&p, &a).await;
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("news/articles");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("original.typ");
    std::fs::write(&path, bytes).unwrap();
    assert_sync_keeps_going(&p, &a, &managed, tmp.path()).await;
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    cleanup(p).await;
}
async fn assert_sync_keeps_going(
    p: &crate::Pool,
    a: &crate::test_support::TestWriter,
    managed: &PostDocumentState,
    content: &std::path::Path,
) {
    std::fs::write(
        content.join("news/articles/sibling.typ"),
        RAW.replace("Original", "Sibling"),
    )
    .unwrap();
    crate::posts::sync_from_dir(p, content).await.unwrap();
    assert_eq!(
        crate::posts::find_title(p, "news", "articles", "sibling")
            .await
            .unwrap()
            .as_deref(),
        Some("Sibling")
    );
    assert!(
        list_external_proposals(p, &a.reader(), &managed.post_id)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        &get_document(p, &a.reader(), &managed.post_id)
            .await
            .unwrap(),
        managed
    );
}
#[tokio::test]
async fn identity_sync_skips_a_managed_file_over_the_size_limit() {
    sync_keeps_going_past(&vec![b'x'; 8 * 1024 * 1024 + 1]).await;
}
#[tokio::test]
async fn identity_sync_skips_a_managed_file_that_is_not_utf8() {
    sync_keeps_going_past(&[0xff, 0xfe, 0x00, 0x61]).await;
}
#[tokio::test]
async fn identity_sync_skips_a_managed_path_that_cannot_be_read() {
    let (p, a) = fixture().await;
    let managed = legacy(&p, &a).await;
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("news/articles");
    std::fs::create_dir_all(dir.join("original.typ")).unwrap();
    assert_sync_keeps_going(&p, &a, &managed, tmp.path()).await;
    cleanup(p).await;
}

#[tokio::test]
async fn identity_recreated_scope_observes_the_new_document_not_the_tombstone() {
    let (p, a) = fixture().await;
    let old = "00000000-0000-4000-8000-000000000001";
    let new = "ffffffff-ffff-4fff-8fff-ffffffffffff";
    let mut tx = crate::content_references::begin_write(&p).await.unwrap();
    for (post, deleted) in [(old, Some(1i64)), (new, None)] {
        sqlx::query(crate::sq("INSERT INTO post_document_heads(post_id,space,category,slug,owner_id,draft_revision,deleted_at,created_at) VALUES($1,'news','articles','original',$2,1,$3,0)"))
  .bind(post).bind(a.user_id).bind(deleted).execute(&mut *tx).await.unwrap();
        sqlx::query(crate::sq("INSERT INTO post_document_revisions(post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) VALUES($1,1,'news','articles','original',$2,$3,$4,0)"))
  .bind(post).bind(RAW).bind(storage::hash(RAW.as_bytes())).bind(a.user_id).execute(&mut *tx).await.unwrap();
    }
    tx.commit().await.unwrap();
    let mut conn = p.acquire().await.unwrap();
    assert_eq!(
        crate::posts::managed_at_in(&mut conn, "news", "articles", "original")
            .await
            .unwrap()
            .as_deref(),
        Some(new)
    );
    drop(conn);
    cleanup(p).await;
}
