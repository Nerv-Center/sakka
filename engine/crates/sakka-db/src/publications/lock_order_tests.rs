//! PostgreSQL row lock order of writes that can queue a publication: the
//! publication queue before the user, as disabling an account locks them.
//! SQLite allows one write transaction at a time and has no row locks.

use crate::test_support::{
    TestWriter, cleanup, hold_publication_queue, operator, pool, wait_until_blocked_by,
};

#[derive(Clone, Copy, Debug)]
enum Write {
    Page,
    Sidebar,
    HomePortal,
}

async fn is_granted(pool: &crate::Pool, writer: &TestWriter, write: Write) -> bool {
    let actor = writer.grant();
    match write {
        Write::Page => matches!(
            crate::pages::begin_operator_write(pool, actor)
                .await
                .unwrap(),
            crate::pages::BeginOperatorWrite::Granted(_)
        ),
        Write::Sidebar => matches!(
            crate::sidebars::begin_operator_write(pool, actor)
                .await
                .unwrap(),
            crate::sidebars::BeginOperatorWrite::Granted(_)
        ),
        Write::HomePortal => matches!(
            crate::settings::admin_write::begin_publication(pool, actor)
                .await
                .unwrap(),
            crate::settings::admin_write::BeginAdminWrite::Granted(_)
        ),
    }
}

/// While the write waits for the queue it holds no lock on its own user, so the
/// account change that has the queue can go on.
#[tokio::test]
async fn a_write_waits_for_the_queue_before_it_locks_its_user() {
    for write in [Write::Page, Write::Sidebar, Write::HomePortal] {
        let pool = pool().await;
        let writer = operator(&pool).await;
        let mut account_change = hold_publication_queue(&pool).await;
        let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(&mut **account_change)
            .await
            .unwrap();
        let mut waiting = {
            let (pool, writer) = (pool.clone(), writer.clone());
            tokio::spawn(async move { is_granted(&pool, &writer, write).await })
        };
        tokio::select! {
            () = wait_until_blocked_by(&pool, pid) => {}
            _ = &mut waiting => panic!("{write:?} did not wait for the queue"),
        }
        let user = sqlx::query("SELECT id FROM users WHERE id=$1 FOR UPDATE NOWAIT")
            .bind(writer.user_id)
            .fetch_one(&mut **account_change)
            .await;
        assert!(user.is_ok(), "{write:?} holds its user: {user:?}");
        account_change.commit().await.unwrap();
        assert!(waiting.await.unwrap(), "{write:?}");
        cleanup(pool).await;
    }
}
