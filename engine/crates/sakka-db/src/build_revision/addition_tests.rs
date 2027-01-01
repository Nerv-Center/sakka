//! Revision-step accounting for newly indexed public file posts.
use super::{
    Policy, capture, check_capture, guard, guard_capture, mark_captured_in, mark_privacy_change_in,
    mark_published_in, public_input_changed, public_pages_ready,
};
use crate::content_references::{self, Connection};
use crate::posts;
use crate::test_support::{cleanup, finish_migrations, pool, pool_at_version};
use crate::{Pool, sq};

type Counters = (i64, i64);

const FIRST_ADDITION: &str =
    "VALUES ('news','general','one','One','2026-01-01',FALSE,'public',NULL,0)";
const SECOND_ADDITION: &str =
    "VALUES ('news','general','two','Two','2026-01-01',FALSE,'public',NULL,0)";

async fn counters(pool: &Pool) -> Counters {
    sqlx::query_as("SELECT revision, public_post_additions FROM public_build_state WHERE id=1")
        .fetch_one(pool)
        .await
        .unwrap()
}

fn delta(before: Counters, after: Counters) -> Counters {
    (after.0 - before.0, after.1 - before.1)
}

async fn seed_routes(pool: &Pool) {
    sqlx::query(
        "INSERT INTO spaces(slug,name,visibility) VALUES \
         ('news','News','public'),('staff','Staff','private')",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO categories(space,slug,name) VALUES \
         ('news','general','General'),('staff','general','General'),('staff','staff-only','Staff')",
    )
    .execute(pool)
    .await
    .unwrap();
}

// Every source is a fixed SQL fragment supplied by the test. Running the rows
// in one INSERT is essential to exercising Postgres's transition table.
async fn insert(conn: &mut Connection, source: &'static str) {
    let sql = format!(
        "INSERT INTO posts(space,category,slug,title,date,draft,visibility,publish_at,file_mtime) \
         {source}"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .execute(conn)
        .await
        .unwrap();
}

async fn insert_and_measure(pool: &Pool, source: &'static str) -> Counters {
    let before = counters(pool).await;
    let mut conn = pool.acquire().await.unwrap();
    insert(&mut conn, source).await;
    drop(conn);
    delta(before, counters(pool).await)
}

#[tokio::test]
async fn only_proven_additions_can_pass_both_checks() {
    let pool = pool().await;
    seed_routes(&pool).await;
    assert_eq!(published(&pool).await, -1);
    assert!(!public_pages_ready(&pool).await.unwrap());
    let captured_revision = counters(&pool).await.0;
    let captured = capture(&pool, Policy::AllowAdditions).await.unwrap();
    assert_eq!(insert_and_measure(&pool, FIRST_ADDITION).await, (1, 1));

    assert!(public_input_changed(
        &guard(&pool, captured_revision).await.unwrap_err()
    ));
    assert!(public_input_changed(
        &check_capture(&pool, captured.strict()).await.unwrap_err()
    ));
    assert!(public_input_changed(
        &guard_capture(&pool, captured.strict()).await.unwrap_err()
    ));

    check_capture(&pool, captured).await.unwrap();
    assert_eq!(insert_and_measure(&pool, SECOND_ADDITION).await, (1, 1));
    let (mut tx, locked) = guard_capture(&pool, captured).await.unwrap();
    assert!(locked.needs_follow_up());
    mark_captured_in(&mut tx, locked).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(published(&pool).await, captured_revision);
    assert!(counters(&pool).await.0 > captured_revision);
    assert!(public_pages_ready(&pool).await.unwrap());

    let exact = capture(&pool, Policy::Exact).await.unwrap();
    check_capture(&pool, exact).await.unwrap();
    let (mut tx, locked) = guard_capture(&pool, exact).await.unwrap();
    assert!(!locked.needs_follow_up());
    mark_captured_in(&mut tx, locked).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(published(&pool).await, counters(&pool).await.0);
    cleanup(pool).await;
}

async fn published(pool: &Pool) -> i64 {
    sqlx::query_scalar("SELECT published_revision FROM public_build_state WHERE id=1")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_late_change_cancels_the_exception() {
    let pool = pool().await;
    seed_routes(&pool).await;
    let revision = counters(&pool).await.0;
    let mut tx = guard(&pool, revision).await.unwrap();
    mark_published_in(&mut tx, revision).await.unwrap();
    tx.commit().await.unwrap();
    let captured = capture(&pool, Policy::AllowAdditions).await.unwrap();
    assert!(public_pages_ready(&pool).await.unwrap());
    assert_eq!(insert_and_measure(&pool, FIRST_ADDITION).await, (1, 1));
    check_capture(&pool, captured).await.unwrap();

    let mut tx = content_references::begin_write(&pool).await.unwrap();
    sqlx::query("UPDATE posts SET visibility='private' WHERE space='news' AND slug='one'")
        .execute(&mut **tx)
        .await
        .unwrap();
    mark_privacy_change_in(&mut tx).await.unwrap();
    tx.commit().await.unwrap();

    let error = guard_capture(&pool, captured).await.unwrap_err();
    assert!(public_input_changed(&error));
    assert_eq!(published(&pool).await, revision);
    assert!(!public_pages_ready(&pool).await.unwrap());
    cleanup(pool).await;
}

async fn seed_managed_source(pool: &Pool) {
    let mut tx = content_references::begin_write(pool).await.unwrap();
    sqlx::query(
        "INSERT INTO post_document_heads (post_id,space,category,slug,draft_revision,created_at) \
         VALUES ('managed','news','general','managed',2,0)",
    )
    .execute(&mut **tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO post_document_revisions \
         (post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) VALUES \
         ('managed',1,'news','general','managed','Original','original',0,0), \
         ('managed',2,'news','general','managed','Changed','changed',0,0)",
    )
    .execute(&mut **tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO post_published_sources (post_id,revision,input_json,space,category,slug) \
         VALUES ('managed',1,'{}','news','general','managed')",
    )
    .execute(&mut **tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn mixed_changes_fail_even_if_the_last_change_is_an_addition() {
    for (reason, change) in [
        (
            "deletion",
            "DELETE FROM posts WHERE space='news' AND slug='one'",
        ),
        (
            "category edit",
            "UPDATE categories SET name='Changed' WHERE space='news' AND slug='general'",
        ),
        (
            "setting",
            "INSERT INTO settings (key,value,updated_at) VALUES ('test.capture','new',0)",
        ),
        (
            "theme assignment",
            "INSERT INTO theme_assignments (scope,theme_slug,updated_at) VALUES ('space.news','vanilla-base',0)",
        ),
        (
            "managed source update",
            "UPDATE post_published_sources SET revision=2 WHERE post_id='managed'",
        ),
        (
            "unknown bump",
            "UPDATE public_build_state SET revision=revision+1 WHERE id=1",
        ),
    ] {
        let pool = pool().await;
        seed_routes(&pool).await;
        if reason == "managed source update" {
            seed_managed_source(&pool).await;
        }
        let captured = capture(&pool, Policy::AllowAdditions).await.unwrap();
        assert_eq!(insert_and_measure(&pool, FIRST_ADDITION).await, (1, 1));
        check_capture(&pool, captured).await.unwrap();

        assert_eq!(
            sqlx::query(change)
                .execute(&pool)
                .await
                .unwrap()
                .rows_affected(),
            1,
            "{reason}"
        );
        assert_eq!(insert_and_measure(&pool, SECOND_ADDITION).await, (1, 1));
        let early = check_capture(&pool, captured).await.unwrap_err();
        let late = guard_capture(&pool, captured).await.unwrap_err();
        assert!(
            public_input_changed(&early) && public_input_changed(&late),
            "{reason}"
        );
        cleanup(pool).await;
    }
}

#[tokio::test]
async fn invalid_or_newer_state_never_moves_publication_back() {
    let pool = pool().await;
    for (change, valid_fresh_capture) in [
        (
            "UPDATE public_build_state SET revision=-1 WHERE id=1",
            false,
        ),
        (
            "UPDATE public_build_state SET public_post_additions=11 WHERE id=1",
            false,
        ),
        (
            "UPDATE public_build_state SET privacy_revision=-1 WHERE id=1",
            false,
        ),
        (
            "UPDATE public_build_state SET privacy_revision=11 WHERE id=1",
            false,
        ),
        (
            "UPDATE public_build_state SET published_revision=-2 WHERE id=1",
            false,
        ),
        (
            "UPDATE public_build_state SET published_revision=-1 WHERE id=1",
            true,
        ),
        (
            "UPDATE public_build_state SET published_revision=11 WHERE id=1",
            false,
        ),
        (
            "UPDATE public_build_state SET revision=9, public_post_additions=2 WHERE id=1",
            true,
        ),
        (
            "UPDATE public_build_state SET public_post_additions=2 WHERE id=1",
            true,
        ),
        (
            "UPDATE public_build_state SET public_post_additions=4 WHERE id=1",
            true,
        ),
        (
            "UPDATE public_build_state SET privacy_revision=4 WHERE id=1",
            true,
        ),
        (
            "UPDATE public_build_state SET published_revision=5 WHERE id=1",
            true,
        ),
        (
            "UPDATE public_build_state SET revision=11, public_post_additions=4, privacy_revision=11 WHERE id=1",
            true,
        ),
        (
            "UPDATE public_build_state SET revision=11, public_post_additions=4, published_revision=11 WHERE id=1",
            true,
        ),
        ("DELETE FROM public_build_state WHERE id=1", false),
    ] {
        sqlx::query(
            "UPDATE public_build_state SET revision=10, public_post_additions=3, \
             privacy_revision=5, published_revision=6 WHERE id=1",
        )
        .execute(&pool)
        .await
        .unwrap();
        let captured = capture(&pool, Policy::AllowAdditions).await.unwrap();
        sqlx::query(change).execute(&pool).await.unwrap();
        assert_eq!(
            capture(&pool, Policy::Exact).await.is_ok(),
            valid_fresh_capture,
            "{change}"
        );
        assert!(check_capture(&pool, captured).await.is_err(), "{change}");
        assert!(guard_capture(&pool, captured).await.is_err(), "{change}");
        if change.contains("published_revision=11") && valid_fresh_capture {
            assert_eq!(published(&pool).await, 11);
        }
    }
    cleanup(pool).await;
}

#[tokio::test]
async fn marking_requires_the_locked_counters_and_respects_rollback() {
    let pool = pool().await;
    seed_routes(&pool).await;
    let published_before = published(&pool).await;
    let captured_revision = counters(&pool).await.0;
    let captured = capture(&pool, Policy::AllowAdditions).await.unwrap();
    assert_eq!(insert_and_measure(&pool, FIRST_ADDITION).await, (1, 1));
    let (mut tx, locked) = guard_capture(&pool, captured).await.unwrap();
    mark_captured_in(&mut tx, locked).await.unwrap();
    let published_in_tx: i64 =
        sqlx::query_scalar("SELECT published_revision FROM public_build_state WHERE id=1")
            .fetch_one(&mut **tx)
            .await
            .unwrap();
    assert_eq!(published_in_tx, captured_revision);
    tx.rollback().await.unwrap();
    assert_eq!(published(&pool).await, published_before);

    for change in [
        "UPDATE public_build_state SET revision=revision+1 WHERE id=1",
        "UPDATE public_build_state SET public_post_additions=public_post_additions+1 WHERE id=1",
        "UPDATE public_build_state SET privacy_revision=revision WHERE id=1",
        "UPDATE public_build_state SET published_revision=revision WHERE id=1",
        "DELETE FROM public_build_state WHERE id=1",
    ] {
        let (mut tx, locked) = guard_capture(&pool, captured).await.unwrap();
        sqlx::query(change).execute(&mut **tx).await.unwrap();
        assert!(
            matches!(
                mark_captured_in(&mut tx, locked).await,
                Err(sqlx::Error::RowNotFound)
            ),
            "{change}"
        );
        tx.rollback().await.unwrap();
        assert_eq!(published(&pool).await, published_before);
    }
    cleanup(pool).await;
}

#[tokio::test]
async fn upgrade_keeps_existing_state() {
    let pool = pool_at_version(140).await;
    sqlx::query(
        "UPDATE public_build_state SET revision=37, privacy_revision=30, published_revision=34 \
         WHERE id=1",
    )
    .execute(&pool)
    .await
    .unwrap();

    finish_migrations(&pool).await;
    let after: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT revision, privacy_revision, published_revision, public_post_additions \
         FROM public_build_state WHERE id=1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after, (37, 30, 34, 0));

    let negative = sqlx::query("UPDATE public_build_state SET public_post_additions=-1 WHERE id=1")
        .execute(&pool)
        .await;
    assert!(negative.is_err());
    cleanup(pool).await;
}

#[tokio::test]
async fn insert_steps_follow_backend_revision_units() {
    let pool = pool().await;
    seed_routes(&pool).await;

    let one_public = insert_and_measure(
        &pool,
        "VALUES ('news','general','one','One','2026-01-01',FALSE,'public',NULL,0)",
    )
    .await;
    let two_public = insert_and_measure(
        &pool,
        "VALUES ('news','general','two','Two','2026-01-01',FALSE,'public',NULL,0), \
                ('news','general','three','Three','2026-01-01',FALSE,'public',NULL,0)",
    )
    .await;
    let public_and_unlisted = insert_and_measure(
        &pool,
        "VALUES ('news','general','four','Four','2026-01-01',FALSE,'public',NULL,0), \
                ('news','general','unlisted','Unlisted','2026-01-01',FALSE,'unlisted',NULL,0)",
    )
    .await;
    let public_and_draft = insert_and_measure(
        &pool,
        "VALUES ('news','general','five','Five','2026-01-01',FALSE,'public',NULL,0), \
                ('news','general','draft','Draft','2026-01-01',TRUE,'private',NULL,0)",
    )
    .await;
    let draft_only = insert_and_measure(
        &pool,
        "VALUES ('news','general','draft-only','Draft','2026-01-01',TRUE,'public',NULL,0)",
    )
    .await;
    let empty = insert_and_measure(
        &pool,
        "SELECT space, category, slug, title, date, draft, visibility, publish_at, file_mtime \
         FROM posts WHERE FALSE",
    )
    .await;

    let before = counters(&pool).await;
    let mut tx = content_references::begin_write(&pool).await.unwrap();
    insert(
        &mut tx,
        "VALUES ('news','general','rollback','Rollback','2026-01-01',FALSE,'public',NULL,0)",
    )
    .await;
    tx.rollback().await.unwrap();
    let rolled_back = delta(before, counters(&pool).await);

    assert_eq!(one_public, (1, 1));
    assert_eq!(
        two_public,
        if cfg!(feature = "sqlite") {
            (2, 2)
        } else {
            (1, 1)
        }
    );
    assert_eq!(
        public_and_unlisted,
        if cfg!(feature = "sqlite") {
            (2, 1)
        } else {
            (1, 0)
        }
    );
    assert_eq!(public_and_draft, (1, 1));
    assert_eq!([draft_only, empty, rolled_back], [(0, 0); 3]);
    cleanup(pool).await;
}

#[tokio::test]
async fn updates_and_ineligible_inserts_never_grant_credit() {
    let pool = pool().await;
    seed_routes(&pool).await;
    let mut tx = content_references::begin_write(&pool).await.unwrap();
    sqlx::query(
        "INSERT INTO post_document_heads \
         (post_id,space,category,slug,draft_revision,created_at,deleted_at) VALUES \
         ('current','news','general','head',1,0,NULL), \
         ('deleted','news','general','tombstone',1,0,1)",
    )
    .execute(&mut **tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO post_document_revisions \
         (post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) VALUES \
         ('current',1,'news','general','head','Original','hash',0,0), \
         ('deleted',1,'news','general','tombstone','Deleted','hash',0,0)",
    )
    .execute(&mut **tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO post_route_reservations(space,category,slug,post_id) \
         VALUES ('news','general','reserved','current')",
    )
    .execute(&mut **tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(
        insert_and_measure(
            &pool,
            "VALUES ('news','general','existing','Original','2026-01-01',FALSE,'public',NULL,0)",
        )
        .await,
        (1, 1)
    );
    let conflict_update = insert_and_measure(
        &pool,
        "VALUES ('news','general','existing','Edited','2026-01-01',FALSE,'public',NULL,0) \
         ON CONFLICT(space,category,slug) DO UPDATE SET title=excluded.title",
    )
    .await;
    let insert_and_update = insert_and_measure(
        &pool,
        "VALUES ('news','general','new','New','2026-01-01',FALSE,'public',NULL,0), \
                ('news','general','existing','Edited again','2026-01-01',FALSE,'public',NULL,0) \
         ON CONFLICT(space,category,slug) DO UPDATE SET title=excluded.title",
    )
    .await;
    assert_eq!(conflict_update, (1, 0));
    assert_eq!(insert_and_update, (2, 1));

    for (reason, source) in [
        (
            "scheduled",
            "VALUES ('news','general','scheduled','Scheduled','2026-01-01',FALSE,'public','2099-01-01',0)",
        ),
        (
            "private post",
            "VALUES ('news','general','private','Private','2026-01-01',FALSE,'private',NULL,0)",
        ),
        (
            "unlisted post",
            "VALUES ('news','general','unlisted','Unlisted','2026-01-01',FALSE,'unlisted',NULL,0)",
        ),
        (
            "private space",
            "VALUES ('staff','general','private-space','Staff','2026-01-01',FALSE,'public',NULL,0)",
        ),
        (
            "missing space",
            "VALUES ('absent','general','missing-space','Absent','2026-01-01',FALSE,'public',NULL,0)",
        ),
        (
            "category in another space",
            "VALUES ('news','staff-only','missing-category','Absent','2026-01-01',FALSE,'public',NULL,0)",
        ),
        (
            "current head",
            "VALUES ('news','general','head','Head','2026-01-01',FALSE,'public',NULL,0)",
        ),
        (
            "tombstone",
            "VALUES ('news','general','tombstone','Deleted','2026-01-01',FALSE,'public',NULL,0)",
        ),
        (
            "reserved address",
            "VALUES ('news','general','reserved','Reserved','2026-01-01',FALSE,'public',NULL,0)",
        ),
    ] {
        assert_eq!(insert_and_measure(&pool, source).await, (1, 0), "{reason}");
    }
    cleanup(pool).await;
}

#[tokio::test]
async fn managed_addresses_and_portable_aliases_stay_protected() {
    use crate::post_documents::{CreateDocumentRequest, PostLocation, SaveKind, SaveMode};
    use sakka_content::content::frontmatter::parse_frontmatter;
    use sakka_content::content::source_envelope::SourceEnvelope;

    const MANAGED: &str = "---\ntitle = \"Original\"\ndate = \"2026-01-01\"\n---\nOriginal body";
    const ALIAS: &str = "---\ntitle = \"Alias\"\ndate = \"2026-01-01\"\n---\nAlias body";

    let pool = pool().await;
    seed_routes(&pool).await;
    sqlx::query("INSERT INTO categories(space,slug,name) VALUES ('news','räkor','Shrimp')")
        .execute(&pool)
        .await
        .unwrap();
    let user = crate::users::create(&pool, "alias-owner", "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&pool, user, "news", "author")
        .await
        .unwrap();
    let actor = crate::test_support::writer(&pool, user).await;
    let managed = crate::post_documents::create_document(
        &pool,
        actor.grant(),
        CreateDocumentRequest {
            mode: SaveMode {
                kind: SaveKind::Explicit,
                edit_session: None,
                schedule_version: None,
            },
            space: "news".into(),
            category: "general".into(),
            slug: Some("ANGSTROM".into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document: SourceEnvelope::parse(MANAGED.into()).unwrap().draft(),
        },
    )
    .await
    .unwrap();
    crate::test_support::move_record(
        &pool,
        &managed.post_id,
        &PostLocation {
            space: "news".into(),
            category: "RÄKOR".into(),
            slug: "ANGSTROM".into(),
        },
    )
    .await
    .unwrap();

    let source_query = "SELECT r.raw_post FROM post_document_heads h JOIN post_document_revisions r \
                        ON r.post_id=h.post_id AND r.revision=h.draft_revision WHERE h.post_id=$1";
    let managed_source_before: String = sqlx::query_scalar(sq(source_query))
        .bind(&managed.post_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(managed_source_before.contains("Original body"));

    let scratch = tempfile::TempDir::new().unwrap();
    let category_dir = scratch.path().join("news").join("räkor");
    std::fs::create_dir_all(&category_dir).unwrap();
    let path = category_dir.join("angstrom.typ");
    std::fs::write(&path, ALIAS).unwrap();
    let (fm, _) = parse_frontmatter(ALIAS).unwrap();
    let row = posts::row_from_fm("news", "räkor", "angstrom", &fm, &path, None);

    let before = counters(&pool).await;
    let mut tx = content_references::begin_write(&pool).await.unwrap();
    let file_upsert = posts::upsert_in(&mut tx, &row).await;
    tx.commit().await.unwrap();
    assert!(file_upsert.is_err());
    assert_eq!(counters(&pool).await, before);

    posts::sync_from_dir(&pool, scratch.path()).await.unwrap();
    let after_reindex = delta(before, counters(&pool).await);
    assert_eq!(after_reindex, (0, 0));
    let managed_source_after: String = sqlx::query_scalar(sq(source_query))
        .bind(&managed.post_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(managed_source_after, managed_source_before);
    assert_eq!(std::fs::read_to_string(path).unwrap(), ALIAS);

    let index: Vec<(String, String, String)> =
        sqlx::query_as("SELECT category,slug,title FROM posts WHERE space='news'")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        index,
        vec![(
            String::from("RÄKOR"),
            String::from("ANGSTROM"),
            String::from("Original")
        )]
    );
    cleanup(pool).await;
}
