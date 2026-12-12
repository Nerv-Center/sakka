//! Address-backed drafts use the real store and public listing queries.
//! All state is temporary; publication checks promote captured source without files.
use super::*;
use crate::publications::posts::tests::public_output_tests::publish;

async fn legacy_baseline_fixture() -> (Pool, crate::test_support::TestWriter, PostDocumentState) {
    let (p, a) = fixture().await;
    let location = PostLocation {
        space: "news".into(),
        category: "articles".into(),
        slug: "legacy".into(),
    };
    let (fm, _) = sakka_content::content::frontmatter::parse_frontmatter(RAW).unwrap();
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
        crate::test_support::insert_baseline_head(&p, &location, RAW, Some(a.user_id), a.user_id)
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
    (p, a, adopted)
}

#[tokio::test]
async fn tombstoning_a_legacy_baseline_keeps_its_published_row() {
    let (p, a, adopted) = legacy_baseline_fixture().await;
    let before = crate::build_revision::read(&p).await.unwrap();
    tombstone_document(&p, a.grant(), &adopted.post_id, "1")
        .await
        .unwrap();
    let rows = crate::posts::list_all(&p, 100, 0).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].slug, "legacy");
    assert!(!rows[0].draft);
    assert_eq!(crate::build_revision::read(&p).await.unwrap(), before);
    cleanup(p).await;
}

#[tokio::test]
async fn saving_a_legacy_baseline_keeps_its_published_row() {
    let (p, a) = fixture().await;
    let location = PostLocation {
        space: "news".into(),
        category: "articles".into(),
        slug: "legacy".into(),
    };
    let (fm, _) = sakka_content::content::frontmatter::parse_frontmatter(RAW).unwrap();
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
        crate::test_support::insert_baseline_head(&p, &location, RAW, Some(a.user_id), a.user_id)
            .await;
    let adopted = crate::post_documents::get_document(&p, &a.reader(), &post_id)
        .await
        .unwrap();
    let mut document = adopted.document.clone();
    document.metadata.title = "Private revision".into();
    save_document(&p, a.grant(), &adopted.post_id, "1", document, None)
        .await
        .unwrap();
    let rows = crate::posts::list_all(&p, 100, 0).await.unwrap();
    assert!(!rows[0].draft);
    assert_eq!(rows[0].title, "Original");
    cleanup(p).await;
}

#[tokio::test]
async fn a_manual_move_takes_the_draft_row_along() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), followed("M", Some("m")))
        .await
        .unwrap();
    let location = PostLocation {
        category: "drafts".into(),
        slug: "chosen".into(),
        ..first.location.clone()
    };
    crate::test_support::move_record(&p, &first.post_id, &location)
        .await
        .unwrap();
    let moved = get_document(&p, &a.reader(), &first.post_id).await.unwrap();
    assert_eq!(moved.location, location);
    assert!(!moved.address_follows_title);
    let rows = crate::posts::list_all(&p, 100, 0).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].category.as_str(), rows[0].slug.as_str()),
        ("drafts", "chosen")
    );
    assert!(rows[0].draft);
    assert_eq!(rows[0].author_id, Some(a.user_id));
    cleanup(p).await;
}

#[tokio::test]
async fn tombstoning_a_never_published_post_removes_its_draft_row_and_restore_brings_it_back() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), request()).await.unwrap();
    tombstone_document(&p, a.grant(), &first.post_id, "1")
        .await
        .unwrap();
    assert!(crate::posts::list_all(&p, 100, 0).await.unwrap().is_empty());
    let (restored, _) = restore_revision(&p, a.grant(), &first.post_id, "1", "1")
        .await
        .unwrap();
    assert_eq!(restored.post_id, first.post_id);
    assert_eq!(restored.location, first.location);
    let rows = crate::posts::list_all(&p, 100, 0).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].slug, "original");
    assert_eq!(rows[0].title, "Original");
    assert!(rows[0].draft);
    cleanup(p).await;
}

#[tokio::test]
async fn the_management_list_skips_a_managed_draft_row_for_a_reader() {
    let (p, a) = fixture().await;
    create_document(&p, a.grant(), request()).await.unwrap();
    let before = list_management_posts(&p, &a.reader(), Some("news"), 100, 0)
        .await
        .unwrap();
    assert_eq!(before.len(), 1);
    assert!(matches!(before[0], ManagementPost::Managed(_)));
    crate::permissions::set(&p, a.user_id, "news", "reader")
        .await
        .unwrap();
    let after = list_management_posts(&p, &a.reader(), Some("news"), 100, 0)
        .await
        .unwrap();
    assert!(after.is_empty());
    cleanup(p).await;
}

fn followed(title: &str, title_slug: Option<&str>) -> CreateDocumentRequest {
    let mut r = request();
    r.slug = None;
    r.title_slug = title_slug.map(str::to_owned);
    r.document.metadata.title = title.into();
    r
}

async fn save_title(
    p: &Pool,
    a: &crate::test_support::TestWriter,
    state: &PostDocumentState,
    title: &str,
    title_slug: Option<&str>,
) -> PostDocumentState {
    let mut document = state.document.clone();
    document.metadata.title = title.into();
    save_document_once(
        p,
        a.grant(),
        &state.post_id,
        &state.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
        document,
        SaveMode::default(),
        title_slug.map(str::to_owned),
    )
    .await
    .unwrap()
}

async fn legacy(p: &Pool, slug: &str) {
    sqlx::query(crate::sq("INSERT INTO posts(space,category,slug,title,date,file_mtime) VALUES('news','articles',$1,'Taken','2026-10-27',0)"))
        .bind(slug).execute(p).await.unwrap();
}

#[tokio::test]
async fn first_save_creates_a_draft_posts_row() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), request()).await.unwrap();
    assert!(!first.document.metadata.draft);
    let row: Option<(bool, String, Option<i64>)> = sqlx::query_as(crate::sq(
        "SELECT draft,title,author_id FROM posts WHERE space=$1 AND category=$2 AND slug=$3",
    ))
    .bind(&first.location.space)
    .bind(&first.location.category)
    .bind(&first.location.slug)
    .fetch_optional(&p)
    .await
    .unwrap();
    assert_eq!(row, Some((true, "Original".into(), Some(a.user_id))));
    cleanup(p).await;
}

#[tokio::test]
async fn public_listing_skips_the_draft_row() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), request()).await.unwrap();
    let indexed = crate::posts::list_all(&p, 100, 0).await.unwrap();
    assert!(indexed.iter().any(|row| row.slug == first.location.slug));
    let public = crate::posts::list_public(&p, 100, 0).await.unwrap();
    assert!(public.iter().all(|row| row.slug != first.location.slug));
    cleanup(p).await;
}

#[tokio::test]
async fn followed_address_skips_taken_slugs_and_keeps_address_for_unusable_titles() {
    let (p, a) = fixture().await;
    legacy(&p, "my-trip").await;
    let result = create_document(&p, a.grant(), followed("My trip", Some("my-trip"))).await;
    assert!(result.is_ok(), "{result:?}");
    let first = result.unwrap();
    assert_eq!(first.location.slug, "my-trip-2");
    assert!(first.address_follows_title);
    let saved = save_title(&p, &a, &first, "!!!", None).await;
    assert_eq!(saved.location, first.location);
    assert!(saved.address_follows_title);
    let same_base = save_title(&p, &a, &saved, "My trip", Some("my-trip")).await;
    assert_eq!(same_base.location.slug, "my-trip-2");
    cleanup(p).await;
}

#[tokio::test]
async fn followed_address_moves_the_draft_row_with_the_title() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), followed("M", Some("m")))
        .await
        .unwrap();
    let saved = save_title(&p, &a, &first, "My trip", Some("my-trip")).await;
    assert_eq!(saved.location.slug, "my-trip");
    let rows = crate::posts::list_all(&p, 100, 0).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].slug, "my-trip");
    assert_eq!(rows[0].title, "My trip");
    assert!(rows[0].draft);
    assert_eq!(rows[0].author_id, Some(a.user_id));
    let persisted = get_document(&p, &a.reader(), &saved.post_id).await.unwrap();
    assert_eq!(persisted, saved);
    let revisions = history(&p, &a.reader(), &saved.post_id).await.unwrap();
    assert_eq!(revisions[0].location.slug, "m");
    assert_eq!(revisions[1].location.slug, "my-trip");
    cleanup(p).await;
}

#[tokio::test]
async fn typed_address_that_is_taken_reports_address_in_use() {
    let (p, a) = fixture().await;
    legacy(&p, "original").await;
    let result = create_document(&p, a.grant(), request()).await;
    assert!(
        matches!(result, Err(DocumentError::AddressInUse)),
        "{result:?}"
    );
    cleanup(p).await;
}

async fn assert_address_is_m(p: &Pool, state: &PostDocumentState) {
    assert_eq!(state.location.slug, "m");
    assert!(!state.address_follows_title);
    let rows = crate::posts::list_all(p, 100, 0).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].slug, "m");
    assert!(rows[0].draft);
}

#[tokio::test]
async fn the_address_stops_following_once_publishing_is_requested() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), followed("M", Some("m")))
        .await
        .unwrap();
    let op = crate::publications::posts::enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let saved = save_title(&p, &a, &first, "My trip", Some("my-trip")).await;
    assert_address_is_m(&p, &saved).await;
    let route: String = sqlx::query_scalar(crate::sq(
        "SELECT slug FROM post_route_reservations WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(route, "m");
    crate::publications::terminal(&p, &op.id, "failed", "Failed build")
        .await
        .unwrap();
    let saved = save_title(&p, &a, &saved, "Later trip", Some("later-trip")).await;
    assert_address_is_m(&p, &saved).await;
    cleanup(p).await;
}

#[tokio::test]
async fn the_address_stops_following_once_a_schedule_is_set() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), followed("M", Some("m")))
        .await
        .unwrap();
    let schedule = crate::post_schedules::schedule_post(
        &p,
        a.grant(),
        &first.post_id,
        crate::post_schedules::ScheduleRequest {
            expected_revision: "1".into(),
            expected_schedule_version: None,
            due_at: "2030-01-01T00:00:00Z".into(),
            request_id: uuid::Uuid::new_v4().to_string(),
        },
    )
    .await
    .unwrap();
    let saved = save_title(&p, &a, &first, "My trip", Some("my-trip")).await;
    assert_address_is_m(&p, &saved).await;
    crate::post_schedules::cancel_schedule(&p, a.grant(), &first.post_id, &schedule.version)
        .await
        .unwrap();
    let saved = save_title(&p, &a, &saved, "Later trip", Some("later-trip")).await;
    assert_address_is_m(&p, &saved).await;
    cleanup(p).await;
}

#[tokio::test]
async fn address_stops_following_after_publish_and_after_a_manual_move() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), followed("M", Some("m")))
        .await
        .unwrap();
    assert!(first.address_follows_title);
    publish(&p, &a, &first.post_id, "1", "address-publish").await;
    let live = get_document(&p, &a.reader(), &first.post_id).await.unwrap();
    assert!(live.live_version.is_some());
    assert!(!live.address_follows_title);
    let saved = save_title(&p, &a, &live, "My trip", Some("my-trip")).await;
    assert_eq!(saved.location.slug, "m");
    let rows = crate::posts::list_all(&p, 100, 0).await.unwrap();
    assert_eq!(rows[0].title, "M");
    assert!(!rows[0].draft);

    let first = create_document(&p, a.grant(), followed("N", Some("n")))
        .await
        .unwrap();
    assert!(first.address_follows_title);
    crate::test_support::move_record(
        &p,
        &first.post_id,
        &PostLocation {
            slug: "chosen".into(),
            ..first.location.clone()
        },
    )
    .await
    .unwrap();
    let moved = get_document(&p, &a.reader(), &first.post_id).await.unwrap();
    assert!(!moved.address_follows_title);
    let saved = save_title(&p, &a, &moved, "New title", Some("new-title")).await;
    assert_eq!(saved.location.slug, "chosen");
    assert!(!saved.address_follows_title);
    cleanup(p).await;
}

#[tokio::test]
async fn a_followed_title_with_a_reserved_name_takes_the_next_suffix() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), followed("M", Some("m")))
        .await
        .unwrap();
    let mut document = first.document.clone();
    document.metadata.title = "Con".into();
    let result = save_document(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        document,
        Some("con".into()),
    )
    .await;
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(result.unwrap().location.slug, "con-2");
    cleanup(p).await;
}

#[tokio::test]
async fn a_followed_title_too_long_for_an_address_keeps_the_address() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), followed("M", Some("m")))
        .await
        .unwrap();
    let title = "a".repeat(300);
    let mut document = first.document.clone();
    document.metadata.title = title.clone();
    let result = save_document(&p, a.grant(), &first.post_id, "1", document, Some(title)).await;
    assert!(result.is_ok(), "{result:?}");
    let saved = result.unwrap();
    assert_eq!(saved.location, first.location);
    assert_eq!(saved.document.metadata.title.len(), 300);
    cleanup(p).await;
}

#[tokio::test]
async fn a_followed_create_never_produces_an_address_over_the_limit() {
    let (p, a) = fixture().await;
    let base = "a".repeat(250);
    legacy(&p, &base).await;
    let mut tx = p.begin().await.unwrap();
    let allocated =
        crate::post_documents::addresses::free_address_in(&mut tx, "news", "articles", &base, None)
            .await;
    assert!(
        matches!(
            allocated,
            Err(DocumentError::Invalid(_) | DocumentError::Limit)
        ),
        "allocator returned {} slug bytes",
        allocated.as_ref().map_or(0, String::len)
    );
    tx.rollback().await.unwrap();
    let result = create_document(&p, a.grant(), followed(&base, Some(&base))).await;
    assert!(
        matches!(
            result,
            Err(DocumentError::Invalid(_) | DocumentError::Limit)
        ),
        "{result:?}"
    );
    let heads: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_document_heads")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(heads, 0);
    cleanup(p).await;
}

#[tokio::test]
async fn a_numbered_address_stays_within_the_site_build_limit() {
    // The site build refuses any address longer than 96 bytes.
    const LIMIT: usize = 96;
    let (p, a) = fixture().await;
    let base = "a".repeat(LIMIT);
    legacy(&p, &base).await;
    let created = create_document(&p, a.grant(), followed(&base, Some(&base)))
        .await
        .unwrap();
    assert_eq!(
        created.location.slug,
        format!("{}-2", "a".repeat(LIMIT - 2))
    );
    cleanup(p).await;
}

#[tokio::test]
async fn a_numbered_address_is_shortened_at_a_word() {
    // Sixteen words take 95 bytes, so "-2" fits only after dropping one.
    let (p, a) = fixture().await;
    let base = ["words"; 16].join("-");
    legacy(&p, &base).await;
    let created = create_document(&p, a.grant(), followed(&base, Some(&base)))
        .await
        .unwrap();
    assert_eq!(
        created.location.slug,
        format!("{}-2", ["words"; 15].join("-"))
    );
    cleanup(p).await;
}

#[tokio::test]
async fn a_title_with_every_suffix_taken_reports_the_limit() {
    let (p, a) = fixture().await;
    legacy(&p, "trip").await;
    for n in 2..=100 {
        legacy(&p, &format!("trip-{n}")).await;
    }
    let result = create_document(&p, a.grant(), followed("Trip", Some("trip"))).await;
    assert!(matches!(result, Err(DocumentError::Limit)), "{result:?}");
    let first = create_document(&p, a.grant(), followed("M", Some("m")))
        .await
        .unwrap();
    let mut document = first.document.clone();
    document.metadata.title = "Trip".into();
    let result = save_document(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        document,
        Some("trip".into()),
    )
    .await;
    assert!(result.is_ok(), "save with all suffixes taken: {result:?}");
    let saved = result.unwrap();
    assert_eq!(saved.location, first.location);
    assert_eq!(saved.document.metadata.title, "Trip");
    cleanup(p).await;
}

#[tokio::test]
async fn no_slug_and_no_usable_title_reports_the_existing_invalid_message() {
    let (p, a) = fixture().await;
    let result = create_document(&p, a.grant(), followed("!!!", None)).await;
    assert!(
        matches!(result, Err(DocumentError::Invalid(ref message)) if message ==
        "This title cannot be used as an address. Enter a slug in Settings."),
        "{result:?}"
    );
    cleanup(p).await;
}

#[tokio::test]
async fn followed_address_moves_reservations_and_preserves_shares_and_references() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), followed("M", Some("m")))
        .await
        .unwrap();
    let mut tx = p.begin().await.unwrap();
    crate::publications::posts::reserve_route(&mut tx, &first.post_id, &first.location)
        .await
        .unwrap();
    let own = crate::post_documents::addresses::free_address_in(
        &mut tx,
        "news",
        "articles",
        "m",
        Some(&first.post_id),
    )
    .await
    .unwrap();
    assert_eq!(own, "m");
    tx.commit().await.unwrap();
    let owner = crate::content_references::at_address(&p, "space", "", "", "news")
        .await
        .unwrap()
        .unwrap();
    let original_reference =
        crate::content_references::at_address(&p, "post", &owner.key, "articles", "m")
            .await
            .unwrap()
            .unwrap();
    sqlx::query(crate::sq("INSERT INTO post_shares(space_slug,category_slug,post_slug,user_id) VALUES('news','articles','m',$1)"))
        .bind(a.user_id).execute(&p).await.unwrap();
    let same = save_title(&p, &a, &first, "M!", Some("m")).await;
    assert_eq!(same.location.slug, "m");
    let saved = save_title(&p, &a, &same, "My trip", Some("my-trip")).await;
    assert_eq!(saved.location.slug, "my-trip");
    let route: (String, String, String) = sqlx::query_as(crate::sq(
        "SELECT slug,category_key,slug_key FROM post_route_reservations WHERE post_id=$1",
    ))
    .bind(&saved.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(
        route,
        ("my-trip".into(), "articles".into(), "my-trip".into())
    );
    let share: String = sqlx::query_scalar("SELECT post_slug FROM post_shares")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(share, "my-trip");
    let reference =
        crate::content_references::at_address(&p, "post", &owner.key, "articles", "my-trip")
            .await
            .unwrap()
            .unwrap();
    assert_eq!(reference.key, original_reference.key);
    cleanup(p).await;
}

#[tokio::test]
async fn managed_claims_are_taken_and_the_last_suffix_is_available() {
    let (p, a) = fixture().await;
    let held = create_document(&p, a.grant(), followed("Trip", Some("trip")))
        .await
        .unwrap();
    // Leave only a tombstoned head: a disposable index is not the address authority.
    sqlx::query(crate::sq("DELETE FROM posts WHERE slug='trip'"))
        .execute(&p)
        .await
        .unwrap();
    tombstone_document(&p, a.grant(), &held.post_id, "1")
        .await
        .unwrap();
    for n in 2..100 {
        legacy(&p, &format!("trip-{n}")).await;
    }
    let first = create_document(&p, a.grant(), followed("Trip", Some("trip")))
        .await
        .unwrap();
    assert_eq!(first.location.slug, "trip-100");
    let saved = save_title(&p, &a, &first, "Trip!", Some("trip")).await;
    assert_eq!(saved.location.slug, "trip-100");
    cleanup(p).await;
}

#[tokio::test]
async fn an_unchanged_save_after_a_restore_keeps_the_address_of_its_revision() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), followed("Alpha", Some("alpha")))
        .await
        .unwrap();
    let beta = save_title(&p, &a, &first, "Beta", Some("beta")).await;
    assert_eq!(beta.location.slug, "beta");
    let (restored, _) = restore_revision(&p, a.grant(), &first.post_id, &beta.draft_revision, "1")
        .await
        .unwrap();
    assert_eq!(restored.document.metadata.title, "Alpha");
    let saved = save_title(&p, &a, &restored, "Alpha", Some("alpha")).await;
    assert_eq!(saved.draft_revision, restored.draft_revision);
    let location: (String, String, String) = sqlx::query_as(crate::sq(
        "SELECT space,category,slug FROM post_document_revisions WHERE post_id=$1 AND revision=$2",
    ))
    .bind(&saved.post_id)
    .bind(saved.draft_revision.parse::<i64>().unwrap())
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(
        saved.location,
        PostLocation {
            space: location.0,
            category: location.1,
            slug: location.2
        }
    );
    cleanup(p).await;
}

#[tokio::test]
async fn failed_revision_write_rolls_back_the_followed_move_and_index() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), followed("M", Some("m")))
        .await
        .unwrap();
    let mut tx = p.begin().await.unwrap();
    crate::publications::posts::reserve_route(&mut tx, &first.post_id, &first.location)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    reject_write(&p, "post_document_revisions", "INSERT").await;
    let mut document = first.document.clone();
    document.metadata.title = "My trip".into();
    let result = save_document(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        document,
        Some("my-trip".into()),
    )
    .await;
    assert!(result.is_err());
    assert_eq!(
        get_document(&p, &a.reader(), &first.post_id).await.unwrap(),
        first
    );
    let rows = crate::posts::list_all(&p, 100, 0).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].slug, "m");
    assert_eq!(rows[0].title, "M");
    let route: String = sqlx::query_scalar("SELECT slug FROM post_route_reservations")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(route, "m");
    cleanup(p).await;
}
