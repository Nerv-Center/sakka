use super::*;
use crate::{Pool, sq};

async fn setup() -> Pool {
    let pool = crate::test_support::pool().await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('game','Game'),('other','Other')")
        .execute(&pool)
        .await
        .unwrap();
    backfill(&pool).await.unwrap();
    pool
}

#[tokio::test]
async fn backfill_is_idempotent_and_keeps_owner_identities_distinct() {
    let pool = setup().await;
    let first = at_address(&pool, "space", "", "", "game")
        .await
        .unwrap()
        .unwrap();
    let other = at_address(&pool, "space", "", "", "other")
        .await
        .unwrap()
        .unwrap();
    backfill(&pool).await.unwrap();
    assert_eq!(
        at_address(&pool, "space", "", "", "game")
            .await
            .unwrap()
            .unwrap()
            .key,
        first.key
    );
    assert_ne!(first.key, other.key);
}

#[tokio::test]
async fn rekey_preserves_identity_and_replacement_gets_a_new_one() {
    let pool = setup().await;
    let old = at_address(&pool, "space", "", "", "game")
        .await
        .unwrap()
        .unwrap();
    let mut tx = pool.begin().await.unwrap();
    rekey(&mut tx, &old.key, "", "", "renamed").await.unwrap();
    let replacement = ensure(&mut tx, "space", "", "", "game").await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        find(&pool, &old.key).await.unwrap().unwrap().slug,
        "renamed"
    );
    assert_ne!(old.key, replacement.key);
}

#[tokio::test]
async fn tombstoned_key_is_not_reassigned_to_new_content() {
    let pool = setup().await;
    let original = at_address(&pool, "space", "", "", "game")
        .await
        .unwrap()
        .unwrap();
    let mut tx = pool.begin().await.unwrap();
    set_state(&mut tx, &original.key, ReferenceState::Deleted)
        .await
        .unwrap();
    let replacement = ensure(&mut tx, "space", "", "", "game").await.unwrap();
    tx.commit().await.unwrap();
    assert_ne!(original.key, replacement.key);
    assert_eq!(find(&pool, &original.key).await.unwrap().unwrap().state, 2);
}

#[tokio::test]
async fn failed_address_change_rolls_back_identity() {
    let pool = setup().await;
    let original = at_address(&pool, "space", "", "", "game")
        .await
        .unwrap()
        .unwrap();
    let mut tx = pool.begin().await.unwrap();
    assert!(
        rekey(&mut tx, &original.key, "", "", "other")
            .await
            .is_err()
    );
    tx.rollback().await.unwrap();
    assert_eq!(
        find(&pool, &original.key).await.unwrap().unwrap().slug,
        "game"
    );
}

#[tokio::test]
async fn backfill_covers_categories_and_posts_without_exposing_other_owners() {
    let pool = setup().await;
    sqlx::query("INSERT INTO categories(space,slug,name) VALUES('game','news','News'),('other','news','News')").execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO posts(space,category,slug,title,date,file_mtime) VALUES('game','news','hello','Hello','2026-01-01',0)").execute(&pool).await.unwrap();
    backfill(&pool).await.unwrap();
    let owner = at_address(&pool, "space", "", "", "game")
        .await
        .unwrap()
        .unwrap();
    let rows = list_owner(&pool, &owner.key).await.unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r.owner_key == owner.key));
    let post = rows.iter().find(|r| r.kind == "post").unwrap();
    assert_eq!(
        (post.category.as_str(), post.slug.as_str()),
        ("news", "hello")
    );
    let total: i64 = sqlx::query_scalar(sq("SELECT COUNT(*) FROM content_references"))
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(total, 5);
}

async fn create_post(pool: &Pool) -> crate::posts::PostRow {
    crate::categories::insert(
        pool,
        &crate::categories::CategoryRow {
            space: "game".into(),
            slug: "news".into(),
            name: "News".into(),
            description: None,
            icon: None,
            color: None,
            sort_order: 0,
        },
    )
    .await
    .unwrap();
    let (fm, _) = sakka_content::content::frontmatter::parse_frontmatter(
        "---\ntitle='Hello'\ndate='2026-01-01'\n---\nBody",
    )
    .unwrap();
    let post = crate::posts::row_from_fm(
        "game",
        "news",
        "hello",
        &fm,
        std::path::Path::new("absent.typ"),
        None,
    );
    crate::posts::upsert(pool, &post).await.unwrap();
    post
}

#[tokio::test]
async fn category_rename_moves_post_references_in_the_same_transaction() {
    let pool = setup().await;
    create_post(&pool).await;
    let before = owned(
        &pool,
        "post",
        "game",
        "news",
        "hello",
        ReferenceState::Active,
    )
    .await
    .unwrap()
    .unwrap();
    crate::categories::rename(&pool, "game", "news", "updates")
        .await
        .unwrap();
    let after = owned(
        &pool,
        "post",
        "game",
        "updates",
        "hello",
        ReferenceState::Active,
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(before.key, after.key);
    assert_eq!(
        crate::posts::list_all(&pool, 10, 0).await.unwrap()[0].category,
        "updates"
    );
}

#[tokio::test]
async fn post_relocation_keeps_identity_and_failed_collision_keeps_old_address() {
    let pool = setup().await;
    let mut post = create_post(&pool).await;
    let before = owned(
        &pool,
        "post",
        "game",
        "news",
        "hello",
        ReferenceState::Active,
    )
    .await
    .unwrap()
    .unwrap();
    post.slug = "updated".into();
    crate::posts::relocate(&pool, "game", "news", "hello", &post)
        .await
        .unwrap();
    assert_eq!(
        find(&pool, &before.key).await.unwrap().unwrap().slug,
        "updated"
    );
    let mut replacement = post.clone();
    replacement.slug = "hello".into();
    crate::posts::upsert(&pool, &replacement).await.unwrap();
    assert!(
        crate::posts::relocate(&pool, "game", "news", "updated", &replacement)
            .await
            .is_err()
    );
    assert_eq!(
        find(&pool, &before.key).await.unwrap().unwrap().slug,
        "updated"
    );
    assert_eq!(crate::posts::list_all(&pool, 10, 0).await.unwrap().len(), 2);
}

#[tokio::test]
async fn trash_restore_keeps_identity_and_permanent_replacement_does_not() {
    let pool = setup().await;
    let post = create_post(&pool).await;
    let before = owned(
        &pool,
        "post",
        "game",
        "news",
        "hello",
        ReferenceState::Active,
    )
    .await
    .unwrap()
    .unwrap();
    crate::posts::trash(&pool, "game", "news", "hello")
        .await
        .unwrap();
    assert_eq!(find(&pool, &before.key).await.unwrap().unwrap().state, 1);
    crate::posts::restore(&pool, &post).await.unwrap();
    assert_eq!(
        owned(
            &pool,
            "post",
            "game",
            "news",
            "hello",
            ReferenceState::Active
        )
        .await
        .unwrap()
        .unwrap()
        .key,
        before.key
    );
    crate::posts::delete(&pool, "game", "news", "hello")
        .await
        .unwrap();
    crate::posts::upsert(&pool, &post).await.unwrap();
    assert_ne!(
        owned(
            &pool,
            "post",
            "game",
            "news",
            "hello",
            ReferenceState::Active
        )
        .await
        .unwrap()
        .unwrap()
        .key,
        before.key
    );
}

#[tokio::test]
async fn space_rename_and_delete_keep_identity_ownership_consistent() {
    let pool = setup().await;
    create_post(&pool).await;
    let owner = at_address(&pool, "space", "", "", "game")
        .await
        .unwrap()
        .unwrap();
    crate::spaces::rename(&pool, "game", "renamed")
        .await
        .unwrap();
    assert_eq!(
        find(&pool, &owner.key).await.unwrap().unwrap().slug,
        "renamed"
    );
    assert_eq!(list_owner(&pool, &owner.key).await.unwrap().len(), 2);
    crate::spaces::delete(&pool, "renamed").await.unwrap();
    assert_eq!(find(&pool, &owner.key).await.unwrap().unwrap().state, 2);
    assert!(list_owner(&pool, &owner.key).await.unwrap().is_empty());
}

#[tokio::test]
async fn filesystem_sync_does_not_remove_a_concurrently_renamed_identity() {
    use std::{
        future::{Future, poll_fn},
        task::Poll,
    };
    let pool = setup().await;
    let mut post = create_post(&pool).await;
    let before = owned(
        &pool,
        "post",
        "game",
        "news",
        "hello",
        ReferenceState::Active,
    )
    .await
    .unwrap()
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let category = dir.path().join("game/news");
    std::fs::create_dir_all(&category).unwrap();
    std::fs::write(
        category.join("hello.typ"),
        "---\ntitle='Hello'\ndate='2026-01-01'\n---\nBody",
    )
    .unwrap();
    let mut tx = begin_write(&pool).await.unwrap();
    let mut sync = Box::pin(crate::posts::sync_from_dir(&pool, dir.path()));
    // The sole connection is held by the mutation. Poll exactly to its first wait.
    poll_fn(|cx| {
        assert!(sync.as_mut().poll(cx).is_pending());
        Poll::Ready(())
    })
    .await;
    post.slug = "updated".into();
    crate::posts::relocate_in(&mut tx, "game", "news", "hello", &post)
        .await
        .unwrap();
    std::fs::rename(category.join("hello.typ"), category.join("updated.typ")).unwrap();
    tx.commit().await.unwrap();
    sync.await.unwrap();
    let after = find(&pool, &before.key).await.unwrap().unwrap();
    assert_eq!((after.slug.as_str(), after.state), ("updated", 0));
    assert_eq!(crate::posts::list_all(&pool, 10, 0).await.unwrap().len(), 1);
}

#[tokio::test]
async fn space_rename_preserves_membership_without_granting_access_to_replacement() {
    let pool = setup().await;
    let user = crate::users::create(&pool, "member", "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&pool, user, "game", "space-admin")
        .await
        .unwrap();
    crate::spaces::rename(&pool, "game", "renamed")
        .await
        .unwrap();
    assert!(
        crate::permissions::get(&pool, user, "renamed")
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        crate::permissions::get(&pool, user, "game")
            .await
            .unwrap()
            .is_none()
    );
    crate::spaces::delete(&pool, "renamed").await.unwrap();
    assert!(
        crate::permissions::get(&pool, user, "renamed")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn relocation_preserves_share_and_access_bit_but_replacement_does_not() {
    let pool = setup().await;
    let mut post = create_post(&pool).await;
    let user = crate::users::create(&pool, "reader", "test", crate::users::Role::User)
        .await
        .unwrap();
    sqlx::query(crate::sq("INSERT INTO post_shares(space_slug,category_slug,post_slug,user_id) VALUES('game','news','hello',$1)"))
        .bind(user).execute(&pool).await.unwrap();
    let bit = crate::post_access::ensure_bit_index(&pool, "game", "news", "hello")
        .await
        .unwrap();
    post.slug = "renamed".into();
    crate::posts::relocate(&pool, "game", "news", "hello", &post)
        .await
        .unwrap();
    let renamed = crate::post_access::ensure_bit_index(&pool, "game", "news", "renamed")
        .await
        .unwrap();
    assert_eq!(bit, renamed);
    let shared: String = sqlx::query_scalar("SELECT post_slug FROM post_shares")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(shared, "renamed");
    post.slug = "hello".into();
    crate::posts::upsert(&pool, &post).await.unwrap();
    let replacement = crate::post_access::ensure_bit_index(&pool, "game", "news", "hello")
        .await
        .unwrap();
    assert_ne!(bit, replacement);
}

const QUEUE_CLOCK: &str = "SELECT last_created_at FROM publication_queue_state WHERE id=1";

/// A hold keeps an address mutation waiting until it ends, as the queue
/// lock did, without advancing the publication queue clock itself.
#[tokio::test]
async fn a_hold_keeps_address_mutations_waiting_until_it_ends() {
    // Several connections, so the mutation waits on the hold and not on the
    // single connection of the SQLite fixture.
    let project = tempfile::TempDir::new().unwrap();
    let pool = crate::test_support::concurrent_pool(project.path()).await;
    let before: i64 = sqlx::query_scalar(sq(QUEUE_CLOCK))
        .fetch_one(&pool)
        .await
        .unwrap();
    let mut hold = begin_hold(&pool).await.unwrap();
    let held: i64 = sqlx::query_scalar(sq(QUEUE_CLOCK))
        .fetch_one(&mut **hold)
        .await
        .unwrap();
    assert_eq!(held, before, "the hold advanced the clock");
    let writer_pool = pool.clone();
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let writer = tokio::spawn(async move {
        let _ = started_tx.send(());
        begin_write(&writer_pool).await?.commit().await
    });
    started_rx.await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(
        !writer.is_finished(),
        "an address mutation ran during a hold"
    );
    hold.commit().await.unwrap();
    tokio::time::timeout(crate::test_support::HANG_LIMIT, writer)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    crate::test_support::cleanup(pool).await;
}

/// The same database file as `pool`, with a busy timeout short enough to
/// outlast in a test.
#[cfg(feature = "sqlite")]
async fn impatient_pool(pool: &Pool) -> Pool {
    let options = pool.connect_options().as_ref().clone();
    sqlx::sqlite::SqlitePoolOptions::new()
        .connect_with(options.busy_timeout(std::time::Duration::from_millis(100)))
        .await
        .unwrap()
}

#[cfg(feature = "sqlite")]
#[tokio::test]
async fn a_writer_waits_for_a_long_content_write() {
    use std::time::Duration;
    let dir = tempfile::tempdir().unwrap();
    let pool = crate::test_support::concurrent_pool(dir.path()).await;
    let impatient = impatient_pool(&pool).await;
    tokio::time::timeout(Duration::from_secs(10), async {
        let content = begin_write(&pool).await.unwrap();
        let (started_tx, started) = tokio::sync::oneshot::channel();
        let writer = tokio::spawn(async move {
            let _ = started_tx.send(());
            crate::begin_write(&impatient).await?.commit().await
        });
        started.await.unwrap();
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert!(!writer.is_finished(), "the writer did not wait");
        content.commit().await.unwrap();
        writer.await.unwrap().unwrap();
    })
    .await
    .unwrap();
}

#[cfg(feature = "sqlite")]
#[tokio::test]
async fn a_content_write_waits_for_a_long_writer() {
    use std::time::Duration;
    let dir = tempfile::tempdir().unwrap();
    let pool = crate::test_support::concurrent_pool(dir.path()).await;
    let impatient = impatient_pool(&pool).await;
    tokio::time::timeout(Duration::from_secs(10), async {
        let writer = crate::begin_write(&pool).await.unwrap();
        let (started_tx, started) = tokio::sync::oneshot::channel();
        let content = tokio::spawn(async move {
            let _ = started_tx.send(());
            begin_write(&impatient).await?.commit().await
        });
        started.await.unwrap();
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert!(!content.is_finished(), "the content write did not wait");
        writer.commit().await.unwrap();
        content.await.unwrap().unwrap();
    })
    .await
    .unwrap();
}

/// None of the three knows the publication, so the first two change nothing
/// and the last one reports that it is missing.
#[cfg(feature = "sqlite")]
#[tokio::test]
async fn ending_a_publication_waits_for_a_long_writer() {
    use crate::publications::{requeue, succeed, terminal};
    use std::time::Duration;
    let dir = tempfile::tempdir().unwrap();
    let pool = crate::test_support::concurrent_pool(dir.path()).await;
    let impatient = impatient_pool(&pool).await;
    tokio::time::timeout(Duration::from_secs(10), async {
        let writer = crate::begin_write(&pool).await.unwrap();
        let (started_tx, started) = tokio::sync::oneshot::channel();
        let ends = tokio::spawn(async move {
            let _ = started_tx.send(());
            tokio::join!(
                requeue(&impatient, "missing"),
                terminal(&impatient, "missing", "failed", "Build failed"),
                succeed(&impatient, "missing"),
            )
        });
        started.await.unwrap();
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert!(!ends.is_finished(), "no end waited");
        writer.commit().await.unwrap();
        let (requeued, ended, succeeded) = ends.await.unwrap();
        requeued.unwrap();
        ended.unwrap();
        let missing = succeeded.unwrap_err();
        assert!(
            matches!(
                missing.downcast_ref::<sqlx::Error>(),
                Some(sqlx::Error::RowNotFound)
            ),
            "{missing:?}"
        );
    })
    .await
    .unwrap();
}

#[cfg(feature = "sqlite")]
#[tokio::test]
async fn activating_a_captured_build_waits_in_the_write_queue() {
    use crate::build_revision::{Policy, capture, guard_capture, mark_captured_in};
    use std::time::Duration;

    let dir = tempfile::tempdir().unwrap();
    let pool = crate::test_support::concurrent_pool(dir.path()).await;
    let impatient = impatient_pool(&pool).await;
    let captured = capture(&pool, Policy::AllowAdditions).await.unwrap();
    let writer = crate::begin_write(&pool).await.unwrap();
    let activation = guard_capture(&impatient, captured);
    tokio::pin!(activation);

    // Outlast the second pool's SQLite busy timeout. A queued activation
    // stays pending instead of failing with "database is locked".
    assert!(
        tokio::time::timeout(Duration::from_millis(400), &mut activation)
            .await
            .is_err()
    );
    writer.commit().await.unwrap();
    let (mut tx, locked) = tokio::time::timeout(crate::test_support::HANG_LIMIT, activation)
        .await
        .unwrap()
        .unwrap();
    // The guard must also retain its place until activation commits.
    let next = crate::begin_write(&impatient);
    tokio::pin!(next);
    assert!(
        tokio::time::timeout(Duration::from_millis(400), &mut next)
            .await
            .is_err()
    );
    mark_captured_in(&mut tx, locked).await.unwrap();
    tx.commit().await.unwrap();
    let writer = tokio::time::timeout(crate::test_support::HANG_LIMIT, next)
        .await
        .unwrap()
        .unwrap();
    writer.rollback().await.unwrap();
}

/// The publication is unknown, so `start` reports that it is not queued.
#[cfg(feature = "sqlite")]
#[tokio::test]
async fn the_records_of_a_build_wait_for_a_long_writer() {
    use crate::{publications, space_exports};
    use std::time::Duration;
    let dir = tempfile::tempdir().unwrap();
    let pool = crate::test_support::concurrent_pool(dir.path()).await;
    let impatient = impatient_pool(&pool).await;
    tokio::time::timeout(Duration::from_secs(10), async {
        let writer = crate::begin_write(&pool).await.unwrap();
        let (started_tx, started) = tokio::sync::oneshot::channel();
        let records = tokio::spawn(async move {
            let _ = started_tx.send(());
            let snapshots = Default::default();
            tokio::join!(
                publications::start(&impatient, "missing", "generation"),
                space_exports::capture(&impatient, "generation", &snapshots),
                space_exports::retain_active(&impatient, None),
            )
        });
        started.await.unwrap();
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert!(!records.is_finished(), "no record waited");
        writer.commit().await.unwrap();
        let (queued, captured, retained) = records.await.unwrap();
        assert_eq!(
            queued.unwrap_err().to_string(),
            "Publication was not queued"
        );
        captured.unwrap();
        retained.unwrap();
    })
    .await
    .unwrap();
}
