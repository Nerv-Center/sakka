//! PostgreSQL row lock order for managed writes: publication queue, user, space, post.
//! SQLite writes begin immediate and hold no row locks, so these tests need PostgreSQL.
use super::write_paths::*;
use super::*;
use std::time::Duration;

const LOCK_NOT_AVAILABLE: &str = "55P03";
const FOREIGN_KEY_VIOLATION: &str = "23503";

/// A transaction holding the `news` row, which a writer's grant read waits for.
struct SpaceHolder {
    tx: sqlx::Transaction<'static, crate::Db>,
    pid: i32,
}

async fn hold_news(p: &crate::Pool) -> SpaceHolder {
    let mut tx = p.begin().await.unwrap();
    let pid = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    crate::grant_authority::lock_space(&mut tx, "news")
        .await
        .unwrap()
        .unwrap();
    SpaceHolder { tx, pid }
}

/// Wait until a transaction on this test's pool is blocked by `holder`.
async fn wait_until_blocked_by(p: &crate::Pool, holder: i32) {
    tokio::time::timeout(crate::test_support::HANG_LIMIT, async {
        loop {
            let blocked: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE application_name=current_setting('application_name') AND $1=ANY(pg_blocking_pids(pid)))")
                .bind(holder)
                .fetch_one(p)
                .await
                .unwrap();
            if blocked {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("The writer never waited for the holder's row lock");
}

/// Whether a row exists and another transaction holds it, from a `FOR UPDATE NOWAIT` read.
fn row_was_locked(probe: Result<Option<sqlx::postgres::PgRow>, sqlx::Error>) -> bool {
    match probe {
        Ok(row) => {
            assert!(row.is_some(), "The probed row does not exist");
            false
        }
        Err(error) => {
            assert_eq!(error_code(&error).as_deref(), Some(LOCK_NOT_AVAILABLE));
            true
        }
    }
}

fn error_code(error: &sqlx::Error) -> Option<String> {
    error
        .as_database_error()
        .and_then(|e| e.code())
        .map(|code| code.into_owned())
}

async fn head_is_locked(p: &crate::Pool, post: &str) -> bool {
    let mut tx = p.begin().await.unwrap();
    let probe =
        sqlx::query("SELECT post_id FROM post_document_heads WHERE post_id=$1 FOR UPDATE NOWAIT")
            .bind(post)
            .fetch_optional(&mut *tx)
            .await;
    tx.rollback().await.unwrap();
    row_was_locked(probe)
}

async fn user_is_locked(p: &crate::Pool, user: i64) -> bool {
    let mut tx = p.begin().await.unwrap();
    let probe = sqlx::query("SELECT id FROM users WHERE id=$1 FOR UPDATE NOWAIT")
        .bind(user)
        .fetch_optional(&mut *tx)
        .await;
    tx.rollback().await.unwrap();
    row_was_locked(probe)
}

async fn permission_is_locked(p: &crate::Pool, user: i64) -> bool {
    let mut tx = p.begin().await.unwrap();
    let probe = sqlx::query(
        "SELECT role FROM space_permissions WHERE user_id=$1 AND space_slug='news' FOR UPDATE NOWAIT",
    )
    .bind(user)
    .fetch_optional(&mut *tx)
    .await;
    tx.rollback().await.unwrap();
    row_was_locked(probe)
}

fn spawn_write(
    p: &crate::Pool,
    owner: &crate::test_support::TestWriter,
    write: ManagedWrite,
    target: &Target,
) -> tokio::task::JoinHandle<Result<(), DocumentError>> {
    let (p, owner, target) = (p.clone(), owner.clone(), target.clone());
    tokio::spawn(async move { run(&p, owner.grant(), write, &target).await })
}

#[tokio::test]
async fn an_explicit_save_does_not_wait_for_a_schedule_row_the_tick_holds() {
    let (p, owner) = fixture().await;
    let first = create_document(&p, owner.grant(), request()).await.unwrap();
    crate::post_schedules::schedule_post(
        &p,
        owner.grant(),
        &first.post_id,
        crate::post_schedules::ScheduleRequest {
            expected_revision: first.draft_revision.clone(),
            expected_schedule_version: None,
            due_at: "2099-01-01T00:00:00Z".into(),
            request_id: uuid::Uuid::new_v4().to_string(),
        },
    )
    .await
    .unwrap();
    let mut holder = p.begin().await.unwrap();
    sqlx::query("SELECT post_id FROM post_document_schedules WHERE post_id=$1 FOR UPDATE")
        .bind(&first.post_id)
        .fetch_one(&mut *holder)
        .await
        .unwrap();

    let mut document = first.document.clone();
    document.body = "Explicit text while the tick holds its schedule".into();
    let result = tokio::time::timeout(
        crate::test_support::HANG_LIMIT,
        save_document(
            &p,
            owner.grant(),
            &first.post_id,
            &first.draft_revision,
            document.clone(),
            None,
        ),
    )
    .await;
    holder.rollback().await.unwrap();
    assert!(result.is_ok());
    let saved = result.unwrap().unwrap();
    assert_ne!(saved.draft_revision, first.draft_revision);
    assert_eq!(saved.document.body, document.body);
    let kept = list_slots(&p, &owner.reader(), &first.post_id)
        .await
        .unwrap();
    assert!(kept.last().unwrap().kept);
    assert_eq!(
        kept.last().unwrap().revision.to_string(),
        saved.draft_revision
    );
    let scheduled: i64 =
        sqlx::query_scalar("SELECT saved_revision FROM post_document_schedules WHERE post_id=$1")
            .bind(&first.post_id)
            .fetch_one(&p)
            .await
            .unwrap();
    assert_eq!(scheduled.to_string(), first.draft_revision);
    cleanup(p).await;
}

#[tokio::test]
async fn every_write_waits_for_the_space_before_locking_the_post() {
    let (p, owner) = admin_owner().await;
    let mut locked_post_first = Vec::new();
    for (index, write) in ALL_WRITES.into_iter().enumerate() {
        let target = prepare(&p, &owner, write, &format!("post-{index}")).await;
        let holder = hold_news(&p).await;
        let running = spawn_write(&p, &owner, write, &target);
        wait_until_blocked_by(&p, holder.pid).await;
        assert!(
            user_is_locked(&p, owner.user_id).await,
            "{write:?} reached the space before the user"
        );
        if head_is_locked(&p, &target.post).await {
            locked_post_first.push(write);
        }
        holder.tx.rollback().await.unwrap();
        let result = running.await.unwrap();
        assert!(result.is_ok(), "{write:?}: {result:?}");
    }
    assert_eq!(locked_post_first, []);
    cleanup(p).await;
}

/// Dispatch presents no credential, so it reaches the head through the stored requester.
#[tokio::test]
async fn schedule_dispatch_waits_for_the_space_before_locking_the_post() {
    let (p, owner) = admin_owner().await;
    let target = prepare(&p, &owner, ManagedWrite::Schedule, "due").await;
    crate::post_schedules::schedule_post(
        &p,
        owner.grant(),
        &target.post,
        schedule_request("2020-01-01T00:00:00Z"),
    )
    .await
    .unwrap();
    let holder = hold_news(&p).await;
    let dispatch_pool = p.clone();
    let running = tokio::spawn(async move {
        crate::post_schedules::dispatch_due_posts(&dispatch_pool, sakka_content::dates::now()).await
    });
    wait_until_blocked_by(&p, holder.pid).await;
    let locked_post_first = head_is_locked(&p, &target.post).await;
    holder.tx.rollback().await.unwrap();
    let admitted = running.await.unwrap().unwrap();
    assert!(!locked_post_first);
    assert_eq!(admitted, 1);
    cleanup(p).await;
}

/// `permissions::set_authorized` locks the space and then writes the permission row,
/// so the grant read must not hold the permission row while it waits for the space.
#[tokio::test]
async fn space_grant_locks_the_space_before_the_permission() {
    let (p, owner) = fixture().await;
    let holder = hold_news(&p).await;
    let (read_pool, user) = (p.clone(), owner.user_id);
    let running = tokio::spawn(async move {
        let mut tx = read_pool.begin().await.unwrap();
        crate::grant_authority::space_grant(&mut tx, user, "news")
            .await
            .is_ok()
    });
    wait_until_blocked_by(&p, holder.pid).await;
    assert!(user_is_locked(&p, user).await);
    let locked_permission_first = permission_is_locked(&p, user).await;
    holder.tx.rollback().await.unwrap();
    assert!(running.await.unwrap());
    assert!(!locked_permission_first);
    cleanup(p).await;
}

/// The same statements in the same order as `permissions::set_authorized`, paused
/// between them. The save then answers from the grant the role change committed.
#[tokio::test]
async fn role_change_during_a_save_does_not_deadlock_and_the_save_sees_it() {
    let (p, owner) = admin_owner().await;
    let target = prepare(&p, &owner, ManagedWrite::Save, "role-change").await;
    let mut change = hold_news(&p).await;
    let running = spawn_write(&p, &owner, ManagedWrite::Save, &target);
    wait_until_blocked_by(&p, change.pid).await;
    crate::permissions::set_in(&mut change.tx, owner.user_id, "news", "reader")
        .await
        .unwrap();
    change.tx.commit().await.unwrap();
    let result = running.await.unwrap();
    assert!(matches!(result, Err(DocumentError::Denied)), "{result:?}");
    cleanup(p).await;
}

/// A space's slug change checks every head that names it, which waits for a head
/// locked by a writer. The writer must not then be waiting for that space.
#[tokio::test]
async fn space_slug_change_during_a_save_does_not_deadlock() {
    let (p, owner) = admin_owner().await;
    let target = prepare(&p, &owner, ManagedWrite::Save, "slug-change").await;
    let mut change = hold_news(&p).await;
    let running = spawn_write(&p, &owner, ManagedWrite::Save, &target);
    wait_until_blocked_by(&p, change.pid).await;
    let renamed = sqlx::query("UPDATE spaces SET slug='renamed' WHERE slug='news'")
        .execute(&mut *change.tx)
        .await;
    let renamed = renamed.map(drop).map_err(|error| error_code(&error));
    change.tx.rollback().await.unwrap();
    let result = running.await.unwrap();
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(renamed, Err(Some(FOREIGN_KEY_VIOLATION.to_string())));
    cleanup(p).await;
}

/// The writer holds the old space's grant, not the new one's, and cannot retry the
/// read in order while it holds the old lock.
#[tokio::test]
async fn head_that_moved_space_during_the_wait_answers_conflict() {
    let (p, owner) = admin_owner().await;
    let target = prepare(&p, &owner, ManagedWrite::Save, "moved-space").await;
    // The adopted authoring session's foreign key pins a head to its space.
    sqlx::query("DELETE FROM authoring_sessions WHERE adopted_post_id=$1")
        .bind(&target.post)
        .execute(&p)
        .await
        .unwrap();
    let mut mover = p.begin().await.unwrap();
    let mover_pid = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *mover)
        .await
        .unwrap();
    sqlx::query("SELECT post_id FROM post_document_heads WHERE post_id=$1 FOR UPDATE")
        .bind(&target.post)
        .fetch_one(&mut *mover)
        .await
        .unwrap();
    let running = spawn_write(&p, &owner, ManagedWrite::Save, &target);
    wait_until_blocked_by(&p, mover_pid).await;
    sqlx::query("UPDATE post_document_heads SET space='other' WHERE post_id=$1")
        .bind(&target.post)
        .execute(&mut *mover)
        .await
        .unwrap();
    mover.commit().await.unwrap();
    let result = running.await.unwrap();
    assert!(matches!(result, Err(DocumentError::Conflict)), "{result:?}");
    cleanup(p).await;
}

/// Deleting a space writes its permission rows, and a grant read locks the space
/// first, so the delete must too.
#[tokio::test]
async fn deleting_a_space_locks_it_before_its_permissions() {
    let (p, owner) = fixture().await;
    let holder = hold_news(&p).await;
    let delete_pool = p.clone();
    let running = tokio::spawn(async move { crate::spaces::delete(&delete_pool, "news").await });
    wait_until_blocked_by(&p, holder.pid).await;
    let locked_permission_first = permission_is_locked(&p, owner.user_id).await;
    holder.tx.rollback().await.unwrap();
    running.await.unwrap().unwrap();
    assert!(!locked_permission_first);
    cleanup(p).await;
}
