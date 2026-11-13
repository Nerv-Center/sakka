//! Removal admission and activation are separate durable boundaries.
use super::*;

#[tokio::test]
async fn removal_admission_keeps_a_legacy_baseline_row() {
    let (p, a, first) = fixture().await;
    let location = PostLocation {
        slug: "legacy".into(),
        ..first.location
    };
    let raw = RAW
        .replace("draft = true\r\n", "")
        .replace("publish_at = \"2030-01-01T12:00:00Z\"\r\n", "");
    let (fm, _) = sakka_content::content::frontmatter::parse_frontmatter(&raw).unwrap();
    let row = crate::posts::row_from_fm(
        "news",
        "articles",
        "legacy",
        &fm,
        std::path::Path::new(""),
        Some(a.user_id),
    );
    crate::posts::upsert(&p, &row).await.unwrap();
    let post_id =
        crate::test_support::insert_baseline_head(&p, &location, &raw, Some(a.user_id), a.user_id)
            .await;
    let adopted = crate::post_documents::get_document(&p, &a.reader(), &post_id)
        .await
        .unwrap();
    let markers: (Option<i64>, Option<i64>) = sqlx::query_as(crate::sq(
        "SELECT live_version,legacy_baseline_revision FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(&adopted.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(markers, (None, Some(1)));
    retire_public_post(&p, &adopted.post_id).await.unwrap();
    let mut tx = p.begin().await.unwrap();
    assert!(!currently_public(&mut tx, &adopted.post_id).await.unwrap());
    tx.commit().await.unwrap();
    enqueue_post_removal(
        &p,
        a.grant(),
        &adopted.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let row: Option<bool> = sqlx::query_scalar(
        "SELECT draft FROM posts WHERE space='news' AND category='articles' AND slug='legacy'",
    )
    .fetch_optional(&p)
    .await
    .unwrap();
    assert_eq!(row, Some(false));
    cleanup(p).await;
}
#[tokio::test]
async fn post_removal_tombstones_and_withdraws_public_a_atomically_on_admission() {
    let (p, a, first) = fixture().await;
    let op = enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input: PublishedPostInput = serde_json::from_str(&op.snapshot_json).unwrap();
    crate::publications::start(&p, &op.id, "generation-a")
        .await
        .unwrap();
    let overlay = list_published_inputs(&p, Some(&input)).await.unwrap();
    receipt(&p, "generation-a", &overlay).await;
    crate::post_exports::finish(&p, "generation-a")
        .await
        .unwrap();
    crate::publications::succeed(&p, &op.id).await.unwrap();
    let key = uuid::Uuid::new_v4().to_string();
    let remove = enqueue_post_removal(&p, a.grant(), &first.post_id, "1", &key)
        .await
        .unwrap();
    assert!(matches!(
        post_documents::get_document(&p, &a.reader(), &first.post_id).await,
        Err(DocumentError::Missing)
    ));
    assert!(
        list_published_inputs(&p, None)
            .await
            .unwrap()
            .posts
            .is_empty()
    );
    assert_eq!(
        enqueue_post_removal(&p, a.grant(), &first.post_id, "1", &key)
            .await
            .unwrap()
            .id,
        remove.id
    );
    assert!(
        enqueue_post(&p, a.grant(), &first.post_id, "1", &key)
            .await
            .is_err()
    );
    crate::publications::start(&p, &remove.id, "generation-remove")
        .await
        .unwrap();
    assert!(crate::publications::succeed(&p, &remove.id).await.is_err());
    let mut removed = list_published_inputs(&p, None).await.unwrap();
    removed.posts.clear();
    receipt(&p, "generation-remove", &removed).await;
    assert!(crate::publications::succeed(&p, &remove.id).await.is_err());
    crate::post_exports::finish(&p, "generation-remove")
        .await
        .unwrap();
    crate::publications::succeed(&p, &remove.id).await.unwrap();
    assert!(
        list_published_inputs(&p, None)
            .await
            .unwrap()
            .posts
            .is_empty()
    );
    assert!(
        crate::posts::find_title(&p, "news", "articles", "article")
            .await
            .unwrap()
            .is_none()
    );
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_document_revisions")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(n, 1);
    cleanup(p).await;
}

#[tokio::test]
async fn post_publication_status_rechecks_owner_and_survives_removal_tombstone() {
    let (p, a, first) = fixture().await;
    let op = enqueue_post_removal(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    assert_eq!(
        operation_for_actor(&p, &a.reader(), &first.post_id, &op.id)
            .await
            .unwrap()
            .id,
        op.id
    );
    let other = crate::users::create(&p, "status-other", "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&p, other, "news", "space-admin")
        .await
        .unwrap();
    assert!(matches!(
        operation_for_actor(
            &p,
            &crate::post_documents::DocumentReader::new(other),
            &first.post_id,
            &op.id
        )
        .await,
        Err(DocumentError::Denied)
    ));
    assert!(matches!(
        operation_for_actor(
            &p,
            &a.reader(),
            &first.post_id,
            &uuid::Uuid::new_v4().to_string()
        )
        .await,
        Err(DocumentError::Missing)
    ));
    crate::permissions::set(&p, a.user_id, "news", "reader")
        .await
        .unwrap();
    assert!(matches!(
        operation_for_actor(&p, &a.reader(), &first.post_id, &op.id).await,
        Err(DocumentError::Denied)
    ));
    cleanup(p).await;
}

/// What the status read answered, as text so a failed comparison names the answer.
async fn status_answer(p: &Pool, user: i64, post: &str, operation: &str) -> &'static str {
    let reader = crate::post_documents::DocumentReader::new(user);
    match operation_for_actor(p, &reader, post, operation).await {
        Ok(_) => "found",
        Err(DocumentError::Missing) => "missing",
        Err(DocumentError::Denied) => "denied",
        Err(other) => panic!("unexpected status answer: {other:?}"),
    }
}

/// A user, a site administrator and the global token's user 0, none with a grant.
async fn callers_without_a_grant(p: &Pool) -> [i64; 3] {
    let user = crate::users::create(p, "status-user", "test", crate::users::Role::User)
        .await
        .unwrap();
    let admin = crate::users::create(p, "status-admin", "test", crate::users::Role::Admin)
        .await
        .unwrap();
    [user, admin, 0]
}

async fn set_visibility(p: &Pool, visibility: &str) {
    sqlx::query(sq("UPDATE spaces SET visibility=$1 WHERE slug='news'"))
        .bind(visibility)
        .execute(p)
        .await
        .unwrap();
}

async fn publication(
    p: &Pool,
    a: &crate::test_support::TestWriter,
    first: &post_documents::PostDocumentState,
) -> Operation {
    let request = uuid::Uuid::new_v4().to_string();
    enqueue_post(p, a.grant(), &first.post_id, "1", &request)
        .await
        .unwrap()
}

#[tokio::test]
async fn publication_status_is_missing_in_a_private_space_without_a_grant() {
    let (p, a, first) = fixture().await;
    let op = publication(&p, &a, &first).await;
    let callers = callers_without_a_grant(&p).await;
    set_visibility(&p, "private").await;
    for caller in callers {
        assert_eq!(
            status_answer(&p, caller, &first.post_id, &op.id).await,
            "missing",
            "caller {caller}"
        );
    }
    cleanup(p).await;
}

#[tokio::test]
async fn publication_status_answers_grant_holders_in_a_private_space() {
    let (p, a, first) = fixture().await;
    let op = publication(&p, &a, &first).await;
    set_visibility(&p, "private").await;
    assert_eq!(
        status_answer(&p, a.user_id, &first.post_id, &op.id).await,
        "found"
    );
    let reader = crate::users::create(&p, "status-reader", "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&p, reader, "news", "reader")
        .await
        .unwrap();
    assert_eq!(
        status_answer(&p, reader, &first.post_id, &op.id).await,
        "denied"
    );
    cleanup(p).await;
}

#[tokio::test]
async fn publication_status_is_denied_in_a_readable_space_without_a_grant() {
    let (p, a, first) = fixture().await;
    let op = publication(&p, &a, &first).await;
    let callers = callers_without_a_grant(&p).await;
    for visibility in ["public", "unlisted"] {
        set_visibility(&p, visibility).await;
        for caller in callers {
            assert_eq!(
                status_answer(&p, caller, &first.post_id, &op.id).await,
                "denied",
                "caller {caller} in a {visibility} space"
            );
        }
    }
    cleanup(p).await;
}

#[tokio::test]
async fn publication_status_is_missing_for_a_missing_post() {
    let (p, a, first) = fixture().await;
    let op = publication(&p, &a, &first).await;
    let absent = uuid::Uuid::new_v4().to_string();
    let [user, admin, global] = callers_without_a_grant(&p).await;
    for caller in [a.user_id, user, admin, global] {
        assert_eq!(
            status_answer(&p, caller, &absent, &op.id).await,
            "missing",
            "caller {caller}"
        );
    }
    cleanup(p).await;
}

#[tokio::test]
async fn publication_status_of_a_tombstoned_post_gives_the_same_answers() {
    let (p, a, first) = fixture().await;
    let request = uuid::Uuid::new_v4().to_string();
    let op = enqueue_post_removal(&p, a.grant(), &first.post_id, "1", &request)
        .await
        .unwrap();
    assert!(matches!(
        post_documents::get_document(&p, &a.reader(), &first.post_id).await,
        Err(DocumentError::Missing)
    ));
    let [stranger, ..] = callers_without_a_grant(&p).await;
    let answer = |user| status_answer(&p, user, &first.post_id, &op.id);
    assert_eq!(answer(a.user_id).await, "found");
    assert_eq!(answer(stranger).await, "denied");
    set_visibility(&p, "private").await;
    assert_eq!(answer(a.user_id).await, "found");
    assert_eq!(answer(stranger).await, "missing");
    crate::permissions::delete(&p, a.user_id, "news")
        .await
        .unwrap();
    assert_eq!(answer(a.user_id).await, "missing");
    set_visibility(&p, "public").await;
    assert_eq!(answer(a.user_id).await, "denied");
    cleanup(p).await;
}

#[tokio::test]
async fn non_blog_space_answers_denied_from_removal() {
    let (p, a, first) = fixture().await;
    sqlx::query("UPDATE spaces SET space_type='wiki' WHERE slug='news'")
        .execute(&p)
        .await
        .unwrap();
    assert!(matches!(
        enqueue_post_removal(
            &p,
            a.grant(),
            &first.post_id,
            "1",
            &uuid::Uuid::new_v4().to_string()
        )
        .await,
        Err(DocumentError::Denied)
    ));
    cleanup(p).await;
}
