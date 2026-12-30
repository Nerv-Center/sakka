use super::*;

use crate::{categories::CategoryRow, test_support::pool};

async fn space(pool: &Pool, slug: &str, name: &str) {
    sqlx::query(crate::sq(
        "INSERT INTO spaces (slug, name, space_type, visibility)
         VALUES ($1, $2, 'blog', 'public')",
    ))
    .bind(slug)
    .bind(name)
    .execute(pool)
    .await
    .unwrap();
}

async fn category(pool: &Pool, space: &str, slug: &str, name: &str) {
    crate::categories::insert(
        pool,
        &CategoryRow {
            space: space.into(),
            slug: slug.into(),
            name: name.into(),
            description: None,
            icon: None,
            color: None,
            sort_order: 0,
        },
    )
    .await
    .unwrap();
}

async fn user(pool: &Pool, name: &str, space: &str) -> i64 {
    let id = crate::users::create(pool, name, "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(pool, id, space, "editor")
        .await
        .unwrap();
    id
}

async fn insert_job(
    pool: &Pool,
    space: &str,
    category: &str,
    target: Option<(&str, &str)>,
    user_id: i64,
    username: &str,
    selected: &[&str],
    now: i64,
) -> anyhow::Result<Deletion> {
    let selected: Vec<String> = selected.iter().map(|value| (*value).into()).collect();
    let new = NewDeletion {
        space,
        category,
        target,
        user_id,
        username,
        selected: &selected,
        remaining: 0,
        now,
    };
    let mut tx = crate::begin_write(pool).await?;
    let row = insert_in(&mut tx, &new).await?;
    tx.commit().await?;
    Ok(row)
}

async fn source_fixture() -> (Pool, i64) {
    let pool = pool().await;
    space(&pool, "desk", "Desk").await;
    category(&pool, "desk", "articles", "Articles").await;
    let user_id = user(&pool, "writer", "desk").await;
    (pool, user_id)
}

#[tokio::test]
async fn inserted_delete_is_unended_until_it_finishes() {
    let (pool, user_id) = source_fixture().await;
    let row = insert_job(
        &pool,
        "desk",
        "articles",
        None,
        user_id,
        "writer",
        &["first", "second"],
        10,
    )
    .await
    .unwrap();

    let current = unended(&pool, "desk", "articles").await.unwrap().unwrap();
    assert_eq!(current.state, state::RUNNING);
    assert_eq!(current.acting_name, "writer");
    assert_eq!(current.started_by, Some(user_id));
    assert!(!unended_into(&pool, "desk", "articles").await.unwrap());
    let mut selected_tx = crate::begin_write(&pool).await.unwrap();
    let selected = selected_among_in(
        &mut selected_tx,
        row.id,
        &["first".into(), "second".into(), "not-selected".into()],
    )
    .await
    .unwrap();
    selected_tx.commit().await.unwrap();
    assert_eq!(
        selected,
        ["first".to_owned(), "second".to_owned()]
            .into_iter()
            .collect()
    );

    let mut tx = crate::begin_write(&pool).await.unwrap();
    finish_in(&mut tx, row.id, 0, 0, 20).await.unwrap();
    tx.commit().await.unwrap();

    assert!(unended(&pool, "desk", "articles").await.unwrap().is_none());
    assert!(deleting_categories(&pool, "desk").await.unwrap().is_empty());
}

#[tokio::test]
async fn unended_in_reads_inside_a_transaction() {
    let (pool, user_id) = source_fixture().await;
    insert_job(
        &pool,
        "desk",
        "articles",
        Some(("target", "articles")),
        user_id,
        "writer",
        &[],
        10,
    )
    .await
    .unwrap();

    let mut tx = crate::begin_write(&pool).await.unwrap();
    assert!(
        unended_in(&mut tx, "desk", "articles")
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        unended_into_in(&mut tx, "target", "articles")
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn a_second_unended_delete_of_a_category_is_refused() {
    let (pool, user_id) = source_fixture().await;
    insert_job(&pool, "desk", "articles", None, user_id, "writer", &[], 10)
        .await
        .unwrap();

    assert!(
        insert_job(&pool, "desk", "articles", None, user_id, "writer", &[], 11,)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn an_ended_delete_does_not_block_a_new_one() {
    let (pool, user_id) = source_fixture().await;
    let first = insert_job(&pool, "desk", "articles", None, user_id, "writer", &[], 10)
        .await
        .unwrap();
    let mut tx = crate::begin_write(&pool).await.unwrap();
    finish_in(&mut tx, first.id, 0, 0, 20).await.unwrap();
    tx.commit().await.unwrap();

    assert!(
        insert_job(&pool, "desk", "articles", None, user_id, "writer", &[], 30,)
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn begin_batch_grants_a_writer_until_the_grant_is_removed() {
    let (pool, user_id) = source_fixture().await;
    let row = insert_job(&pool, "desk", "articles", None, user_id, "writer", &[], 10)
        .await
        .unwrap();

    match begin_batch(&pool, row.id).await.unwrap() {
        BatchStart::Granted(tx, current) => {
            assert_eq!(current.id, row.id);
            tx.commit().await.unwrap();
        }
        _ => panic!("expected a granted batch"),
    }
    crate::permissions::delete(&pool, user_id, "desk")
        .await
        .unwrap();
    assert!(matches!(
        begin_batch(&pool, row.id).await.unwrap(),
        BatchStart::LostAccess(current) if current.id == row.id
    ));
}

#[tokio::test]
async fn begin_batch_checks_the_target_space() {
    let (pool, user_id) = source_fixture().await;
    space(&pool, "target", "Target").await;
    category(&pool, "target", "articles", "Target Articles").await;
    let row = insert_job(
        &pool,
        "desk",
        "articles",
        Some(("target", "articles")),
        user_id,
        "writer",
        &[],
        10,
    )
    .await
    .unwrap();
    assert!(unended_into(&pool, "target", "articles").await.unwrap());

    assert!(matches!(
        begin_batch(&pool, row.id).await.unwrap(),
        BatchStart::LostAccess(current) if current.id == row.id
    ));
}

#[tokio::test]
async fn begin_batch_refuses_a_disabled_account_that_keeps_its_role() {
    let (pool, user_id) = source_fixture().await;
    let row = insert_job(&pool, "desk", "articles", None, user_id, "writer", &[], 10)
        .await
        .unwrap();
    for disabled in [true, false] {
        sqlx::query(sq("UPDATE users SET disabled=$1 WHERE id=$2"))
            .bind(disabled)
            .bind(user_id)
            .execute(&pool)
            .await
            .unwrap();
        let refused = matches!(
            begin_batch(&pool, row.id).await.unwrap(),
            BatchStart::LostAccess(current) if current.id == row.id
        );
        assert_eq!(refused, disabled);
    }
}

#[tokio::test]
async fn begin_batch_refuses_a_deleted_account() {
    let (pool, user_id) = source_fixture().await;
    let row = insert_job(&pool, "desk", "articles", None, user_id, "writer", &[], 10)
        .await
        .unwrap();
    crate::users::delete(&pool, user_id).await.unwrap();

    match begin_batch(&pool, row.id).await.unwrap() {
        BatchStart::LostAccess(current) => {
            assert_eq!(current.acting_user_id, None);
            assert_eq!(current.acting_name, "writer");
        }
        _ => panic!("expected lost access"),
    }
}

#[tokio::test]
async fn begin_batch_is_idle_for_a_stopped_delete() {
    let (pool, user_id) = source_fixture().await;
    let row = insert_job(&pool, "desk", "articles", None, user_id, "writer", &[], 10)
        .await
        .unwrap();
    record_stop(&pool, row.id, reason::STOPPED_BY, Some("writer"), 20)
        .await
        .unwrap();

    assert!(matches!(
        begin_batch(&pool, row.id).await.unwrap(),
        BatchStart::Idle
    ));
}

#[tokio::test]
async fn begin_batch_reports_a_deleted_target_space() {
    let (pool, user_id) = source_fixture().await;
    space(&pool, "target", "Target").await;
    category(&pool, "target", "articles", "Target Articles").await;
    crate::permissions::set(&pool, user_id, "target", "editor")
        .await
        .unwrap();
    let row = insert_job(
        &pool,
        "desk",
        "articles",
        Some(("target", "articles")),
        user_id,
        "writer",
        &[],
        10,
    )
    .await
    .unwrap();

    let mut tx = crate::begin_write(&pool).await.unwrap();
    sqlx::query(crate::sq(
        "DELETE FROM space_permissions WHERE space_slug=$1",
    ))
    .bind("target")
    .execute(&mut **tx)
    .await
    .unwrap();
    sqlx::query(crate::sq("DELETE FROM categories WHERE space=$1"))
        .bind("target")
        .execute(&mut **tx)
        .await
        .unwrap();
    sqlx::query(crate::sq("DELETE FROM spaces WHERE slug=$1"))
        .bind("target")
        .execute(&mut **tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert!(matches!(
        begin_batch(&pool, row.id).await.unwrap(),
        BatchStart::TargetMissing(current) if current.id == row.id
    ));
}

#[tokio::test]
async fn record_wait_stops_after_the_limit() {
    let (pool, user_id) = source_fixture().await;
    let row = insert_job(&pool, "desk", "articles", None, user_id, "writer", &[], 10)
        .await
        .unwrap();

    assert_eq!(
        record_wait(&pool, row.id, 100, 300).await.unwrap(),
        Wait::Waiting
    );
    assert_eq!(
        record_wait(&pool, row.id, 399, 300).await.unwrap(),
        Wait::Waiting
    );
    assert_eq!(
        record_wait(&pool, row.id, 400, 300).await.unwrap(),
        Wait::TimedOut
    );
    let current = unended(&pool, "desk", "articles").await.unwrap().unwrap();
    assert_eq!(current.state, state::STOPPED);
    assert_eq!(current.stop_reason.as_deref(), Some(reason::PUBLISHING));
}

#[tokio::test]
async fn runnable_skips_a_waiting_delete_for_ten_seconds() {
    let (pool, user_id) = source_fixture().await;
    let row = insert_job(&pool, "desk", "articles", None, user_id, "writer", &[], 10)
        .await
        .unwrap();
    record_wait(&pool, row.id, 100, 300).await.unwrap();
    assert!(runnable(&pool, 109).await.unwrap().is_empty());
    assert_eq!(runnable(&pool, 110).await.unwrap(), vec![row.id]);

    let mut tx = crate::begin_write(&pool).await.unwrap();
    record_progress_in(
        &mut tx,
        row.id,
        &Progress {
            to_general: 1,
            to_target: 2,
            remaining: 3,
            phase: phase::RECORDS,
            now: 101,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(runnable(&pool, 101).await.unwrap(), vec![row.id]);
}

#[tokio::test]
async fn stop_resume_and_keep_follow_their_states() {
    let (pool, user_id) = source_fixture().await;
    let second_user = crate::users::create(&pool, "resumer", "test", crate::users::Role::User)
        .await
        .unwrap();
    insert_job(&pool, "desk", "articles", None, user_id, "writer", &[], 10)
        .await
        .unwrap();

    let mut tx = crate::begin_write(&pool).await.unwrap();
    match stop_in(&mut tx, "desk", "articles", "stopper", 20)
        .await
        .unwrap()
    {
        Transition::Done(current) => {
            assert_eq!(current.stop_detail.as_deref(), Some("stopper"));
        }
        other => panic!("expected stop to finish, got {other:?}"),
    }
    tx.commit().await.unwrap();

    let mut tx = crate::begin_write(&pool).await.unwrap();
    assert!(matches!(
        stop_in(&mut tx, "desk", "articles", "stopper", 21)
            .await
            .unwrap(),
        Transition::WrongState(current) if current.state == state::STOPPED
    ));
    tx.commit().await.unwrap();

    let mut tx = crate::begin_write(&pool).await.unwrap();
    match resume_in(&mut tx, "desk", "articles", second_user, "resumer", 30)
        .await
        .unwrap()
    {
        Transition::Done(current) => {
            assert_eq!(current.acting_user_id, Some(second_user));
            assert_eq!(current.acting_name, "resumer");
            assert_eq!(current.stop_reason, None);
        }
        other => panic!("expected resume to finish, got {other:?}"),
    }
    tx.commit().await.unwrap();

    let mut tx = crate::begin_write(&pool).await.unwrap();
    assert!(matches!(
        keep_in(&mut tx, "desk", "articles", 40).await.unwrap(),
        Transition::WrongState(current) if current.state == state::RUNNING
    ));
    tx.commit().await.unwrap();

    let mut tx = crate::begin_write(&pool).await.unwrap();
    stop_in(&mut tx, "desk", "articles", "stopper", 50)
        .await
        .unwrap();
    let kept = keep_in(&mut tx, "desk", "articles", 60).await.unwrap();
    match kept {
        Transition::Done(current) => assert_eq!(current.ended_at, Some(60)),
        other => panic!("expected keep to finish, got {other:?}"),
    }
    tx.commit().await.unwrap();

    let mut tx = crate::begin_write(&pool).await.unwrap();
    assert!(matches!(
        stop_in(&mut tx, "desk", "articles", "stopper", 70)
            .await
            .unwrap(),
        Transition::WrongState(current) if current.state == state::KEPT
    ));
    tx.commit().await.unwrap();

    let mut tx = crate::begin_write(&pool).await.unwrap();
    assert!(matches!(
        stop_in(&mut tx, "desk", "missing", "stopper", 80)
            .await
            .unwrap(),
        Transition::Missing
    ));
    assert!(matches!(
        resume_in(&mut tx, "desk", "missing", second_user, "resumer", 80)
            .await
            .unwrap(),
        Transition::Missing
    ));
    assert!(matches!(
        keep_in(&mut tx, "desk", "missing", 80).await.unwrap(),
        Transition::Missing
    ));
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn record_stop_changes_only_a_running_delete() {
    let (pool, user_id) = source_fixture().await;
    let row = insert_job(&pool, "desk", "articles", None, user_id, "writer", &[], 10)
        .await
        .unwrap();
    let mut tx = crate::begin_write(&pool).await.unwrap();
    stop_in(&mut tx, "desk", "articles", "stopper", 20)
        .await
        .unwrap();
    keep_in(&mut tx, "desk", "articles", 30).await.unwrap();
    tx.commit().await.unwrap();

    record_stop(&pool, row.id, reason::SERVER_ERROR, Some("ignored"), 40)
        .await
        .unwrap();
    let current =
        sqlx::query_as::<_, Deletion>(crate::sq("SELECT * FROM category_deletions WHERE id=$1"))
            .bind(row.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(current.state, state::KEPT);
}

#[tokio::test]
async fn list_for_space_names_the_target_and_drops_old_ended_rows() {
    let (pool, user_id) = source_fixture().await;
    space(&pool, "target", "Target").await;
    category(&pool, "target", "target-category", "Target Category").await;
    let row = insert_job(
        &pool,
        "desk",
        "articles",
        Some(("target", "target-category")),
        user_id,
        "writer",
        &[],
        10,
    )
    .await
    .unwrap();
    let mut tx = crate::begin_write(&pool).await.unwrap();
    finish_in(&mut tx, row.id, 0, 0, 50).await.unwrap();
    tx.commit().await.unwrap();

    assert!(list_for_space(&pool, "desk", 100).await.unwrap().is_empty());
    let listed = list_for_space(&pool, "desk", 50).await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].target_space_name.as_deref(), Some("Target"));
    assert_eq!(
        listed[0].target_category_name.as_deref(),
        Some("Target Category")
    );
}

#[tokio::test]
async fn view_finds_one_delete_with_its_target_names() {
    let (pool, user_id) = source_fixture().await;
    space(&pool, "target", "Target").await;
    category(&pool, "target", "target-category", "Target Category").await;
    let row = insert_job(
        &pool,
        "desk",
        "articles",
        Some(("target", "target-category")),
        user_id,
        "writer",
        &[],
        10,
    )
    .await
    .unwrap();

    let viewed = view(&pool, row.id).await.unwrap().unwrap();
    assert_eq!(viewed.target_space_name.as_deref(), Some("Target"));
    assert_eq!(
        viewed.target_category_name.as_deref(),
        Some("Target Category")
    );
    assert!(view(&pool, -1).await.unwrap().is_none());
}

#[tokio::test]
async fn delete_ended_before_keeps_unended_rows() {
    let (pool, user_id) = source_fixture().await;
    let first = insert_job(&pool, "desk", "articles", None, user_id, "writer", &[], 1)
        .await
        .unwrap();
    let mut tx = crate::begin_write(&pool).await.unwrap();
    finish_in(&mut tx, first.id, 0, 0, 10).await.unwrap();
    tx.commit().await.unwrap();

    let second = insert_job(&pool, "desk", "articles", None, user_id, "writer", &[], 20)
        .await
        .unwrap();
    assert_eq!(delete_ended_before(&pool, 11).await.unwrap(), 1);
    assert!(unended(&pool, "desk", "articles").await.unwrap().is_some());
    assert_eq!(
        sqlx::query_scalar::<_, i64>(crate::sq(
            "SELECT COUNT(*) FROM category_deletions WHERE id=$1"
        ))
        .bind(second.id)
        .fetch_one(&pool)
        .await
        .unwrap(),
        1
    );
}
