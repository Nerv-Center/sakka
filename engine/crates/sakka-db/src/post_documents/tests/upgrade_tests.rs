//! Upgrading heads saved before draft slots, versions and draft rows existed.
use super::*;
use crate::publications::posts::tests::public_output_tests::publish;
use sakka_content::content::table_sources::{CsvDelimiter, TableMappingV1};

const CONN: &str = "22222222-2222-4222-8222-222222222222";
const BIND: &str = "11111111-1111-4111-8111-111111111111";

async fn untouched(p: &Pool, a: &crate::test_support::TestWriter) -> (String, String) {
    let post = crate::test_support::insert_baseline_head(
        p,
        &PostLocation {
            space: "news".into(),
            category: "articles".into(),
            slug: "adopted".into(),
        },
        RAW,
        Some(a.user_id),
        a.user_id,
    )
    .await;
    upgrade_documents(p).await.unwrap();
    let hash = sqlx::query_scalar(crate::sq(
        "SELECT source_hash FROM post_document_revisions WHERE post_id=$1 AND revision=1",
    ))
    .bind(&post)
    .fetch_one(p)
    .await
    .unwrap();
    (post, hash)
}

async fn assert_kept(p: &Pool, post: &str) {
    for table in [
        "post_document_heads",
        "post_document_versions",
        "post_published_sources",
    ] {
        let count: i64 = sqlx::query_scalar(crate::sq(&format!(
            "SELECT COUNT(*) FROM {table} WHERE post_id=$1",
        )))
        .bind(post)
        .fetch_one(p)
        .await
        .unwrap();
        assert_eq!(count, 1, "{table}");
    }
    for table in ["post_document_revisions", "post_document_draft_slots"] {
        let count: i64 = sqlx::query_scalar(crate::sq(&format!(
            "SELECT COUNT(*) FROM {table} WHERE post_id=$1",
        )))
        .bind(post)
        .fetch_one(p)
        .await
        .unwrap();
        assert!(count >= 1, "{table}");
    }
}

async fn connection(p: &Pool, a: &crate::test_support::TestWriter) {
    crate::permissions::set(p, a.user_id, "news", "space-admin")
        .await
        .unwrap();
    let actor = crate::test_support::writer(p, a.user_id).await;
    crate::table_sources::create(
        p,
        actor.grant(),
        "news",
        CONN,
        "Source",
        "https://example.com/data.csv",
        &TableMappingV1::Csv {
            delimiter: CsvDelimiter::Comma,
            header: false,
        },
    )
    .await
    .unwrap();
}

async fn forget_upgrade_data(p: &Pool, post: &str) {
    sqlx::query(crate::sq("UPDATE post_document_heads SET live_version=NULL,base_version=NULL,draft_publish_hash=NULL WHERE post_id=$1"))
        .bind(post).execute(p).await.unwrap();
    sqlx::query(crate::sq(
        "DELETE FROM post_document_versions WHERE post_id=$1",
    ))
    .bind(post)
    .execute(p)
    .await
    .unwrap();
    sqlx::query(crate::sq(
        "DELETE FROM post_document_draft_slots WHERE post_id=$1",
    ))
    .bind(post)
    .execute(p)
    .await
    .unwrap();
}

async fn add_revisions(p: &Pool, post: &str, first: i64, last: i64) {
    for n in first..=last {
        sqlx::query(crate::sq("INSERT INTO post_document_revisions(post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) SELECT post_id,CAST($2 AS BIGINT),space,category,slug,raw_post,source_hash,created_by,CAST($3 AS BIGINT) FROM post_document_revisions WHERE post_id=$1 AND revision=1"))
            .bind(post).bind(n).bind(1000+n).execute(p).await.unwrap();
    }
    sqlx::query(crate::sq(
        "UPDATE post_document_heads SET draft_revision=$1,revision_counter=$1 WHERE post_id=$2",
    ))
    .bind(last)
    .bind(post)
    .execute(p)
    .await
    .unwrap();
}

async fn break_draft(p: &Pool, post: &str) {
    sqlx::query(crate::sq("INSERT INTO post_document_revisions(post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) SELECT post_id,2,space,category,slug,'not a post',$2,created_by,2000 FROM post_document_revisions WHERE post_id=$1 AND revision=1"))
        .bind(post).bind("0".repeat(64)).execute(p).await.unwrap();
    sqlx::query(crate::sq(
        "UPDATE post_document_heads SET draft_revision=2,revision_counter=2 WHERE post_id=$1",
    ))
    .bind(post)
    .execute(p)
    .await
    .unwrap();
}

async fn slots(p: &Pool, post: &str) -> Vec<(i64, i64, bool, i64, Option<i64>)> {
    sqlx::query_as(crate::sq("SELECT slot,revision,kept,saved_at,saved_by FROM post_document_draft_slots WHERE post_id=$1 ORDER BY slot"))
        .bind(post).fetch_all(p).await.unwrap()
}

fn second() -> CreateDocumentRequest {
    CreateDocumentRequest {
        slug: Some("second".into()),
        ..request()
    }
}

#[tokio::test]
async fn upgrade_turns_a_baseline_into_a_live_version() {
    let (p, a) = fixture().await;
    let post = crate::test_support::insert_baseline_head(
        &p,
        &PostLocation {
            space: "news".into(),
            category: "articles".into(),
            slug: "adopted".into(),
        },
        RAW,
        Some(a.user_id),
        a.user_id,
    )
    .await;
    sqlx::query("UPDATE post_document_heads SET draft_publish_hash=NULL")
        .execute(&p)
        .await
        .unwrap();
    let created_at: i64 = sqlx::query_scalar(crate::sq(
        "SELECT created_at FROM post_document_revisions WHERE post_id=$1 AND revision=1",
    ))
    .bind(&post)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(
        upgrade_documents(&p).await.unwrap(),
        UpgradeReport {
            upgraded: 1,
            skipped: vec![]
        }
    );
    let head: (Option<i64>, Option<i64>, Option<String>, Option<i64>, Option<i64>) = sqlx::query_as(crate::sq("SELECT published_revision,legacy_baseline_revision,legacy_baseline_hash,live_version,base_version FROM post_document_heads WHERE post_id=$1"))
        .bind(&post).fetch_one(&p).await.unwrap();
    assert_eq!(head, (Some(1), None, None, Some(1), Some(1)));
    let hash: Option<String> = sqlx::query_scalar(crate::sq(
        "SELECT draft_publish_hash FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(&post)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(
        hash,
        Some(
            crate::post_documents::storage::publish_hash(
                &SourceEnvelope::parse(RAW.into()).unwrap()
            )
            .unwrap()
        )
    );
    let versions: Vec<(i64, i64, String, bool, i64, Option<i64>, String)> = sqlx::query_as(crate::sq("SELECT version,revision,origin,draft,published_at,published_by,raw_post FROM post_document_versions WHERE post_id=$1"))
        .bind(&post).fetch_all(&p).await.unwrap();
    assert_eq!(
        versions,
        vec![(1, 1, "legacy".into(), false, created_at, None, RAW.into())]
    );
    let sources: Vec<(i64, Option<String>, String, String, String)> = sqlx::query_as(crate::sq("SELECT revision,operation_id,space,category,slug FROM post_published_sources WHERE post_id=$1"))
        .bind(&post).fetch_all(&p).await.unwrap();
    assert_eq!(
        sources,
        vec![(1, None, "news".into(), "articles".into(), "adopted".into())]
    );
    let rows: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM posts WHERE space='news' AND category='articles' AND slug='adopted'",
    )
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(rows, 1);
    assert_eq!(
        slots(&p, &post).await,
        vec![(1, 1, false, created_at, Some(a.user_id))]
    );
    let document = get_document(&p, &a.reader(), &post).await.unwrap();
    assert_eq!(document.status.state, PostState::Published);
    assert_eq!(document.status.live.unwrap().version, 1);
    cleanup(p).await;
}

#[tokio::test]
async fn upgrade_seeds_slots_versions_and_rows_once() {
    let (p, a) = fixture().await;
    let published = create_document(&p, a.grant(), request()).await.unwrap();
    publish(&p, &a, &published.post_id, "1", "generation-a").await;
    forget_upgrade_data(&p, &published.post_id).await;
    crate::test_support::insert_baseline_head(
        &p,
        &PostLocation {
            space: "news".into(),
            category: "articles".into(),
            slug: "adopted".into(),
        },
        RAW,
        Some(a.user_id),
        a.user_id,
    )
    .await;
    let draft = create_document(&p, a.grant(), second()).await.unwrap();
    forget_upgrade_data(&p, &draft.post_id).await;
    sqlx::query("DELETE FROM posts WHERE space='news' AND category='articles' AND slug='second'")
        .execute(&p)
        .await
        .unwrap();
    let report = upgrade_documents(&p).await.unwrap();
    assert_eq!(report.upgraded, 3);
    assert!(report.skipped.is_empty());
    let queries = [
        "SELECT COUNT(*) FROM post_document_draft_slots",
        "SELECT COUNT(*) FROM post_document_versions",
        "SELECT COUNT(*) FROM post_published_sources",
        "SELECT COUNT(*) FROM posts",
        "SELECT COUNT(*) FROM post_document_revisions",
    ];
    let mut counts = Vec::new();
    for query in queries {
        counts.push(
            sqlx::query_scalar::<_, i64>(crate::sq(query))
                .fetch_one(&p)
                .await
                .unwrap(),
        );
    }
    assert_eq!(&counts[..4], &[3, 2, 2, 3]);
    assert_eq!(
        upgrade_documents(&p).await.unwrap(),
        UpgradeReport {
            upgraded: 0,
            skipped: vec![]
        }
    );
    for (query, before) in queries.into_iter().zip(counts) {
        let after: i64 = sqlx::query_scalar(crate::sq(query))
            .fetch_one(&p)
            .await
            .unwrap();
        assert_eq!(after, before, "{query}");
    }
    let draft: bool = sqlx::query_scalar(
        "SELECT draft FROM posts WHERE space='news' AND category='articles' AND slug='second'",
    )
    .fetch_one(&p)
    .await
    .unwrap();
    assert!(draft);
    cleanup(p).await;
}

#[tokio::test]
async fn upgrade_gives_every_published_head_a_live_version() {
    let (p, a) = fixture().await;
    let post = create_document(&p, a.grant(), request())
        .await
        .unwrap()
        .post_id;
    publish(&p, &a, &post, "1", "generation-a").await;
    forget_upgrade_data(&p, &post).await;
    let before = get_document(&p, &a.reader(), &post).await.unwrap();
    assert_eq!(before.status.live, None);
    assert_eq!(before.status.state, PostState::Draft);
    upgrade_documents(&p).await.unwrap();
    let after = get_document(&p, &a.reader(), &post).await.unwrap();
    assert_eq!(after.status.state, PostState::Published);
    let live = after.status.live.unwrap();
    assert_eq!(live.version, 1);
    assert_eq!(live.published_by.map(|person| person.id), Some(a.user_id));
    let published_at: i64 = sqlx::query_scalar(crate::sq("SELECT o.updated_at/1000 FROM publication_operations o JOIN post_published_sources s ON s.operation_id=o.id WHERE s.post_id=$1"))
        .bind(&post).fetch_one(&p).await.unwrap();
    assert_eq!(live.published_at, published_at);
    let origin: String = sqlx::query_scalar(crate::sq(
        "SELECT origin FROM post_document_versions WHERE post_id=$1 AND version=1",
    ))
    .bind(&post)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(origin, "editor");
    cleanup(p).await;
}

#[tokio::test]
async fn upgrade_seeds_the_newest_five_revisions_as_slots() {
    let (p, a) = fixture().await;
    let post = create_document(&p, a.grant(), request())
        .await
        .unwrap()
        .post_id;
    add_revisions(&p, &post, 2, 8).await;
    forget_upgrade_data(&p, &post).await;
    upgrade_documents(&p).await.unwrap();
    let slots = slots(&p, &post).await;
    assert_eq!(
        slots.iter().map(|s| (s.0, s.1, s.2)).collect::<Vec<_>>(),
        vec![
            (1, 4, false),
            (2, 5, false),
            (3, 6, false),
            (4, 7, false),
            (5, 8, false)
        ]
    );
    assert_eq!(slots[4].3, 1008);
    assert!(slots.iter().all(|s| s.4 == Some(a.user_id)));
    assert_eq!(count(&p).await, 8);
    cleanup(p).await;
}

#[tokio::test]
async fn upgrade_keeps_a_waiting_schedule_revision_as_a_kept_slot() {
    let (p, a) = fixture().await;
    let post = create_document(&p, a.grant(), request())
        .await
        .unwrap()
        .post_id;
    add_revisions(&p, &post, 2, 2).await;
    crate::post_schedules::schedule_post(
        &p,
        a.grant(),
        &post,
        crate::post_schedules::ScheduleRequest {
            expected_revision: "2".into(),
            expected_schedule_version: None,
            due_at: "2030-01-01T00:00:00Z".into(),
            request_id: uuid::Uuid::new_v4().to_string(),
        },
    )
    .await
    .unwrap();
    add_revisions(&p, &post, 3, 8).await;
    forget_upgrade_data(&p, &post).await;
    let second = create_document(&p, a.grant(), second())
        .await
        .unwrap()
        .post_id;
    crate::post_schedules::schedule_post(
        &p,
        a.grant(),
        &second,
        crate::post_schedules::ScheduleRequest {
            expected_revision: "1".into(),
            expected_schedule_version: None,
            due_at: "2030-01-01T00:00:00Z".into(),
            request_id: uuid::Uuid::new_v4().to_string(),
        },
    )
    .await
    .unwrap();
    forget_upgrade_data(&p, &second).await;
    upgrade_documents(&p).await.unwrap();
    assert_eq!(
        slots(&p, &post)
            .await
            .iter()
            .map(|s| (s.0, s.1, s.2))
            .collect::<Vec<_>>(),
        vec![
            (1, 2, true),
            (2, 5, false),
            (3, 6, false),
            (4, 7, false),
            (5, 8, false)
        ]
    );
    assert_eq!(
        slots(&p, &second)
            .await
            .iter()
            .map(|s| (s.0, s.1, s.2))
            .collect::<Vec<_>>(),
        vec![(1, 1, true)]
    );
    cleanup(p).await;
}

#[tokio::test]
async fn upgrade_skips_a_broken_head_and_finishes_the_rest() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), request())
        .await
        .unwrap()
        .post_id;
    let second = create_document(&p, a.grant(), second())
        .await
        .unwrap()
        .post_id;
    forget_upgrade_data(&p, &first).await;
    forget_upgrade_data(&p, &second).await;
    break_draft(&p, &first).await;
    assert_eq!(
        upgrade_documents(&p).await.unwrap(),
        UpgradeReport {
            upgraded: 1,
            skipped: vec![(
                "news/articles/original".into(),
                "Private post metadata is missing, stale or corrupt".into()
            )],
        }
    );
    assert!(slots(&p, &first).await.is_empty());
    let hash: Option<String> = sqlx::query_scalar(crate::sq(
        "SELECT draft_publish_hash FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(&first)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(hash, None);
    assert_eq!(
        slots(&p, &second)
            .await
            .iter()
            .map(|s| (s.0, s.1, s.2))
            .collect::<Vec<_>>(),
        vec![(1, 1, false)]
    );
    cleanup(p).await;
}

#[tokio::test]
async fn catalog_backfill_skips_a_broken_head() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), request())
        .await
        .unwrap()
        .post_id;
    let second = create_document(&p, a.grant(), second())
        .await
        .unwrap()
        .post_id;
    break_draft(&p, &first).await;
    sqlx::query(crate::sq(
        "DELETE FROM post_document_catalog WHERE post_id=$1",
    ))
    .bind(&second)
    .execute(&p)
    .await
    .unwrap();
    let result = crate::post_documents::catalog::backfill(&p).await;
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(
        result.unwrap(),
        vec![crate::post_documents::catalog::SkippedHead {
            post_id: first,
            location: "news/articles/original".into(),
            reason: "Private post metadata is missing, stale or corrupt".into(),
        }]
    );
    let rows: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM post_document_catalog WHERE post_id=$1",
    ))
    .bind(&second)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(rows, 1);
    cleanup(p).await;
}

#[tokio::test]
async fn upgrade_skips_a_baseline_whose_published_source_already_exists() {
    let (p, a) = fixture().await;
    let post = crate::test_support::insert_baseline_head(
        &p,
        &PostLocation {
            space: "news".into(),
            category: "articles".into(),
            slug: "adopted".into(),
        },
        RAW,
        Some(a.user_id),
        a.user_id,
    )
    .await;
    sqlx::query(crate::sq("INSERT INTO post_published_sources(post_id,revision,input_json,operation_id,generation,space,category,slug) VALUES($1,1,'{}',NULL,NULL,'news','articles','adopted')"))
        .bind(&post).execute(&p).await.unwrap();
    let healthy = create_document(&p, a.grant(), request())
        .await
        .unwrap()
        .post_id;
    forget_upgrade_data(&p, &healthy).await;

    let report = upgrade_documents(&p).await.unwrap();
    assert_eq!(
        report,
        UpgradeReport {
            upgraded: 1,
            skipped: vec![(
                "news/articles/adopted".into(),
                "Published source already exists".into()
            )],
        }
    );
    let head: (Option<i64>, Option<i64>, Option<i64>) = sqlx::query_as(crate::sq(
        "SELECT legacy_baseline_revision,published_revision,live_version FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(&post)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(head, (Some(1), None, None));
    let versions: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM post_document_versions WHERE post_id=$1",
    ))
    .bind(&post)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(versions, 0);
    assert_eq!(slots(&p, &healthy).await.len(), 1);
    cleanup(p).await;
}

#[tokio::test]
async fn release_removes_an_untouched_adopted_post() {
    let (p, a) = fixture().await;
    let (post, hash) = untouched(&p, &a).await;
    assert!(
        crate::post_documents::release_untouched_record(&p, &post, &hash)
            .await
            .unwrap()
    );
    let heads: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(&post)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(heads, 0);
    let posts: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM posts WHERE space='news' AND category='articles' AND slug='adopted'",
    )
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(posts, 1);
    cleanup(p).await;
}

#[tokio::test]
async fn release_keeps_a_post_with_a_waiting_schedule() {
    let (p, a) = fixture().await;
    let (post, hash) = untouched(&p, &a).await;
    sqlx::query(crate::sq("INSERT INTO post_document_schedules(post_id,version,saved_revision,due_at,requested_by,requested_at,request_id,state,operation_id) VALUES($1,1,1,'2030-01-01T00:00:00Z',$2,0,'schedule-1','waiting',NULL)"))
        .bind(&post).bind(a.user_id).execute(&p).await.unwrap();
    assert!(
        !crate::post_documents::release_untouched_record(&p, &post, &hash)
            .await
            .unwrap()
    );
    assert_kept(&p, &post).await;
    cleanup(p).await;
}

#[tokio::test]
async fn release_keeps_a_post_with_a_schedule_request() {
    let (p, a) = fixture().await;
    let (post, hash) = untouched(&p, &a).await;
    sqlx::query(crate::sq("INSERT INTO post_schedule_requests(request_id,post_id,actor_id,saved_revision,expected_version,due_at,result_json) VALUES('schedule-1',$1,$2,1,NULL,'2030-01-01T00:00:00Z','{}')"))
        .bind(&post).bind(a.user_id).execute(&p).await.unwrap();
    assert!(
        !crate::post_documents::release_untouched_record(&p, &post, &hash)
            .await
            .unwrap()
    );
    assert_kept(&p, &post).await;
    cleanup(p).await;
}

#[tokio::test]
async fn release_keeps_a_post_created_in_the_editor() {
    let (p, a) = fixture().await;
    let (post, hash) = untouched(&p, &a).await;
    sqlx::query(crate::sq("INSERT INTO post_document_creation_receipts(actor_id,space,request_id,request_hash,post_id,revision) VALUES($1,'news','create-1','hash',$2,1)"))
        .bind(a.user_id).bind(&post).execute(&p).await.unwrap();
    assert!(
        !crate::post_documents::release_untouched_record(&p, &post, &hash)
            .await
            .unwrap()
    );
    assert_kept(&p, &post).await;
    cleanup(p).await;
}

#[tokio::test]
async fn release_keeps_a_post_with_a_second_revision() {
    let (p, a) = fixture().await;
    let (post, hash) = untouched(&p, &a).await;
    sqlx::query(crate::sq("INSERT INTO post_document_revisions(post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) SELECT post_id,CAST(2 AS BIGINT),space,category,slug,raw_post,source_hash,created_by,created_at FROM post_document_revisions WHERE post_id=$1 AND revision=1"))
        .bind(&post).execute(&p).await.unwrap();
    assert!(
        !crate::post_documents::release_untouched_record(&p, &post, &hash)
            .await
            .unwrap()
    );
    assert_kept(&p, &post).await;
    cleanup(p).await;
}

#[tokio::test]
async fn release_keeps_a_post_with_publication_work() {
    let (p, a) = fixture().await;
    let (post, hash) = untouched(&p, &a).await;
    sqlx::query(crate::sq(
        "INSERT INTO post_publication_resources(post_id) VALUES($1)",
    ))
    .bind(&post)
    .execute(&p)
    .await
    .unwrap();
    assert!(
        !crate::post_documents::release_untouched_record(&p, &post, &hash)
            .await
            .unwrap()
    );
    assert_kept(&p, &post).await;
    cleanup(p).await;
}

#[tokio::test]
async fn release_keeps_an_exported_post() {
    let (p, a) = fixture().await;
    let (post, hash) = untouched(&p, &a).await;
    sqlx::query("INSERT INTO post_export_generations(generation,receipt_json,finalized) VALUES('generation-x','{}',TRUE)")
        .execute(&p).await.unwrap();
    sqlx::query(crate::sq("INSERT INTO post_export_routes(generation,post_id,space,category,slug) VALUES('generation-x',$1,'news','articles','adopted')"))
        .bind(&post).execute(&p).await.unwrap();
    assert!(
        !crate::post_documents::release_untouched_record(&p, &post, &hash)
            .await
            .unwrap()
    );
    assert_kept(&p, &post).await;
    cleanup(p).await;
}

#[tokio::test]
async fn release_keeps_a_post_with_a_table_candidate() {
    let (p, a) = fixture().await;
    let (post, hash) = untouched(&p, &a).await;
    connection(&p, &a).await;
    sqlx::query(crate::sq("INSERT INTO table_source_candidates(id,owner_id,space_slug,post_id,draft_session_id,binding_id,connection_id,connection_revision,starting_id,starting_hash,csv_utf8,sha256,fetched_at,expires_at) VALUES('candidate-1',$1,'news',$2,NULL,$3,$4,1,NULL,NULL,'a','x','2026-01-01T00:00:00Z',0)"))
        .bind(a.user_id).bind(&post).bind(BIND).bind(CONN).execute(&p).await.unwrap();
    assert!(
        !crate::post_documents::release_untouched_record(&p, &post, &hash)
            .await
            .unwrap()
    );
    assert_kept(&p, &post).await;
    cleanup(p).await;
}

#[tokio::test]
async fn release_keeps_a_post_whose_session_has_a_table_candidate() {
    let (p, a) = fixture().await;
    let (post, hash) = untouched(&p, &a).await;
    connection(&p, &a).await;
    sqlx::query(crate::sq("INSERT INTO authoring_sessions(owner_id,space_slug,draft_session_id,adopted_post_id,expires_at) VALUES($1,'news','session-1',$2,0)"))
        .bind(a.user_id).bind(&post).execute(&p).await.unwrap();
    sqlx::query(crate::sq("INSERT INTO table_source_candidates(id,owner_id,space_slug,post_id,draft_session_id,binding_id,connection_id,connection_revision,starting_id,starting_hash,csv_utf8,sha256,fetched_at,expires_at) VALUES('candidate-1',$1,'news',NULL,'session-1',$2,$3,1,NULL,NULL,'a','x','2026-01-01T00:00:00Z',0)"))
        .bind(a.user_id).bind(BIND).bind(CONN).execute(&p).await.unwrap();
    assert!(
        !crate::post_documents::release_untouched_record(&p, &post, &hash)
            .await
            .unwrap()
    );
    assert_kept(&p, &post).await;
    cleanup(p).await;
}

#[tokio::test]
async fn release_keeps_a_post_when_the_file_hash_differs() {
    let (p, a) = fixture().await;
    let (post, _hash) = untouched(&p, &a).await;
    assert!(
        !crate::post_documents::release_untouched_record(&p, &post, &"0".repeat(64))
            .await
            .unwrap()
    );
    assert_kept(&p, &post).await;
    cleanup(p).await;
}

#[tokio::test]
async fn release_keeps_a_trashed_post() {
    let (p, a) = fixture().await;
    let (post, hash) = untouched(&p, &a).await;
    sqlx::query(crate::sq(
        "UPDATE post_document_heads SET deleted_at=1 WHERE post_id=$1",
    ))
    .bind(&post)
    .execute(&p)
    .await
    .unwrap();
    assert!(
        !crate::post_documents::release_untouched_record(&p, &post, &hash)
            .await
            .unwrap()
    );
    assert_kept(&p, &post).await;
    cleanup(p).await;
}
