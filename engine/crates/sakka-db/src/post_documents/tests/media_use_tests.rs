//! Media lookups respect draft access and renames keep schedules off automatic text.

use super::*;

#[tokio::test]
async fn a_draft_naming_a_file_is_hidden_from_another_author() {
    let (pool, author_a) = fixture().await;
    let author_b_id =
        crate::users::create(&pool, "another-author", "test", crate::users::Role::User)
            .await
            .unwrap();
    crate::permissions::set(&pool, author_b_id, "news", "author")
        .await
        .unwrap();
    let author_b = crate::test_support::writer(&pool, author_b_id).await;
    let mut draft = request();
    draft.document.body = "#media(\"b.png\")".into();
    let post = create_document(&pool, author_a.grant(), draft)
        .await
        .unwrap();

    let owner_uses = drafts_using(&pool, &author_a.reader(), "b.png")
        .await
        .unwrap();
    assert_eq!(owner_uses, vec![post.location.clone()]);
    let other_uses = drafts_using(&pool, &author_b.reader(), "b.png")
        .await
        .unwrap();
    assert_eq!(other_uses, Vec::<PostLocation>::new());
    let texts = draft_texts(&pool, &author_b.reader(), None).await.unwrap();
    assert!(!texts.iter().any(|(location, _)| location == &post.location));
    cleanup(pool).await;
}

/// A move of a file locks every space whose cover it is, so a read of the
/// drafts in several spaces must not hold one while it waits for the next.
#[cfg(feature = "postgres")]
#[tokio::test]
async fn drafts_are_read_while_a_move_holds_their_space() {
    let (pool, author) = fixture().await;
    crate::permissions::set(&pool, author.user_id, "other", "author")
        .await
        .unwrap();
    for space in ["news", "other"] {
        let mut draft = request();
        draft.space = space.into();
        draft.document.body = "#media(\"b.png\")".into();
        create_document(&pool, author.grant(), draft).await.unwrap();
    }
    let mut moving = crate::media::rename::begin(&pool).await.unwrap();
    crate::grant_authority::lock_space(&mut moving, "other")
        .await
        .unwrap();
    let reader = author.reader();
    let reads = async {
        let uses = drafts_using(&pool, &reader, "b.png").await.unwrap();
        let texts = draft_texts(&pool, &reader, None).await.unwrap();
        (uses.len(), texts.len())
    };
    let found = tokio::time::timeout(std::time::Duration::from_secs(10), reads)
        .await
        .expect("the reads do not wait for the move");
    assert_eq!(found, (2, 2));
    drop(moving);
    cleanup(pool).await;
}

async fn scheduled_media_post(
    pool: &crate::Pool,
    author: &crate::test_support::TestWriter,
) -> PostDocumentState {
    let mut draft = request();
    draft.document.body = "#media(\"a.png\")".into();
    let post = create_document(pool, author.grant(), draft).await.unwrap();
    assert_eq!(post.draft_revision, "1");
    crate::post_schedules::schedule_post(
        pool,
        author.grant(),
        &post.post_id,
        crate::post_schedules::ScheduleRequest {
            expected_revision: post.draft_revision.clone(),
            expected_schedule_version: None,
            due_at: "2030-01-01T00:00:00Z".into(),
            request_id: uuid::Uuid::new_v4().to_string(),
        },
    )
    .await
    .unwrap();
    post
}

async fn scheduled_source(pool: &crate::Pool, post: &str) -> (i64, String) {
    sqlx::query_as(crate::sq(
        "SELECT sc.saved_revision,r.raw_post FROM post_document_schedules sc JOIN post_document_revisions r ON r.post_id=sc.post_id AND r.revision=sc.saved_revision WHERE sc.post_id=$1 AND sc.state='waiting'",
    ))
    .bind(post)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn a_post_whose_scheduled_revision_names_a_file_is_listed_once() {
    let (pool, author) = fixture().await;
    let post = scheduled_media_post(&pool, &author).await;
    let uses = drafts_using(&pool, &author.reader(), "a.png")
        .await
        .unwrap();
    assert_eq!(uses, vec![post.location.clone()]);
    let mut document = post.document.clone();
    document.body = "No image".into();
    save_document_once(
        &pool,
        author.grant(),
        &post.post_id,
        &post.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
        document,
        SaveMode {
            kind: SaveKind::Automatic,
            edit_session: Some("media-use".into()),
            schedule_version: None,
        },
        None,
    )
    .await
    .unwrap();
    assert!(
        scheduled_source(&pool, &post.post_id)
            .await
            .1
            .contains("#media(\"a.png\")")
    );
    let uses = drafts_using(&pool, &author.reader(), "a.png")
        .await
        .unwrap();
    assert_eq!(uses, vec![post.location.clone()]);
    cleanup(pool).await;
}

#[tokio::test]
async fn draft_texts_include_a_waiting_scheduled_revision() {
    let (pool, author) = fixture().await;
    let post = scheduled_media_post(&pool, &author).await;
    let texts = draft_texts(&pool, &author.reader(), Some(&post.location))
        .await
        .unwrap();
    assert_eq!(
        texts.len(),
        1,
        "a schedule on the draft adds no second entry"
    );
    let mut document = post.document.clone();
    document.body = "No image".into();
    save_document_once(
        &pool,
        author.grant(),
        &post.post_id,
        &post.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
        document,
        SaveMode {
            kind: SaveKind::Automatic,
            edit_session: Some("media-use".into()),
            schedule_version: None,
        },
        None,
    )
    .await
    .unwrap();
    for location in [None, Some(&post.location)] {
        let texts: Vec<_> = draft_texts(&pool, &author.reader(), location)
            .await
            .unwrap()
            .into_iter()
            .filter(|(found, _)| found == &post.location)
            .map(|(_, text)| text)
            .collect();
        assert!(
            texts.iter().any(|text| text.contains("No image")),
            "{texts:?}"
        );
        assert!(
            texts.iter().any(|text| text.contains("#media(\"a.png\")")),
            "{texts:?}"
        );
    }
    cleanup(pool).await;
}

#[tokio::test]
async fn a_rename_rewrites_the_scheduled_revision_and_leaves_the_schedule_off_automatic_saves() {
    let (pool, author) = fixture().await;
    let post = scheduled_media_post(&pool, &author).await;
    let mut document = post.document.clone();
    document.body = "#media(\"a.png\") half-typed".into();
    let saved = save_document_once(
        &pool,
        author.grant(),
        &post.post_id,
        &post.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
        document,
        SaveMode {
            kind: SaveKind::Automatic,
            edit_session: Some("media-rename".into()),
            schedule_version: None,
        },
        None,
    )
    .await
    .unwrap();
    assert_ne!(saved.draft_revision, "1");
    assert_eq!(scheduled_source(&pool, &post.post_id).await.0, 1);
    let result = rewrite_draft_media(&pool, author.grant(), &[("a.png".into(), "b.png".into())])
        .await
        .unwrap();
    assert!(result.failed.is_empty());
    let (revision, raw) = scheduled_source(&pool, &post.post_id).await;
    assert!(raw.contains("#media(\"b.png\")"));
    assert!(!raw.contains("half-typed"));
    let kept: bool = sqlx::query_scalar(crate::sq(
        "SELECT EXISTS(SELECT 1 FROM post_document_draft_slots WHERE post_id=$1 AND revision=$2 AND kept=TRUE)",
    ))
    .bind(&post.post_id)
    .bind(revision)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(kept);
    let head = get_document(&pool, &author.reader(), &post.post_id)
        .await
        .unwrap();
    assert_eq!(head.document.body, "#media(\"b.png\") half-typed");
    assert_ne!(head.draft_revision, revision.to_string());
    cleanup(pool).await;
}

#[tokio::test]
async fn a_rename_keeps_the_schedule_on_a_scheduled_draft() {
    let (pool, author) = fixture().await;
    let post = scheduled_media_post(&pool, &author).await;
    let result = rewrite_draft_media(&pool, author.grant(), &[("a.png".into(), "b.png".into())])
        .await
        .unwrap();
    assert!(result.failed.is_empty());
    let (revision, raw) = scheduled_source(&pool, &post.post_id).await;
    let head = get_document(&pool, &author.reader(), &post.post_id)
        .await
        .unwrap();
    assert_ne!(head.draft_revision, post.draft_revision);
    assert_eq!(head.draft_revision, revision.to_string());
    assert!(raw.contains("#media(\"b.png\")"));
    let kept: bool = sqlx::query_scalar(crate::sq(
        "SELECT EXISTS(SELECT 1 FROM post_document_draft_slots WHERE post_id=$1 AND revision=$2 AND kept=TRUE)",
    ))
    .bind(&post.post_id)
    .bind(revision)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(kept);
    cleanup(pool).await;
}

#[tokio::test]
async fn a_rename_finds_a_post_whose_only_scheduled_revision_names_the_file() {
    let (pool, author) = fixture().await;
    let post = scheduled_media_post(&pool, &author).await;
    let mut document = post.document.clone();
    document.body = "No image".into();
    let saved = save_document_once(
        &pool,
        author.grant(),
        &post.post_id,
        &post.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
        document,
        SaveMode {
            kind: SaveKind::Automatic,
            edit_session: Some("media-rename".into()),
            schedule_version: None,
        },
        None,
    )
    .await
    .unwrap();
    let (revision, raw) = scheduled_source(&pool, &post.post_id).await;
    assert_eq!(revision, 1);
    assert!(raw.contains("#media(\"a.png\")"));
    assert_eq!(saved.document.body, "No image");
    let result = rewrite_draft_media(&pool, author.grant(), &[("a.png".into(), "b.png".into())])
        .await
        .unwrap();
    assert!(result.rewritten.contains(&post.location));
    assert!(result.failed.is_empty());
    let (_, raw) = scheduled_source(&pool, &post.post_id).await;
    assert!(raw.contains("#media(\"b.png\")"));
    let head = get_document(&pool, &author.reader(), &post.post_id)
        .await
        .unwrap();
    assert_eq!(head.document.body, "No image");
    assert_eq!(head.draft_revision, saved.draft_revision);
    cleanup(pool).await;
}
