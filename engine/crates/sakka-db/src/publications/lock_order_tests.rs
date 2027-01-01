//! PostgreSQL row lock order of writes that take the publication queue: the
//! queue before the user, as disabling an account locks them. A page draft
//! needs no queue and does not wait for it. A publication that finishes locks
//! its space before the build state and the post.
//! SQLite allows one write transaction at a time and has no row locks.

use crate::test_support::{
    HANG_LIMIT, TestWriter, cleanup, hold_publication_queue, operator, pool, seed, space_write,
    wait_until_blocked_by,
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

async fn backend_pid(tx: &mut crate::WriteTransaction) -> i32 {
    sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut ***tx)
        .await
        .unwrap()
}

/// While the write waits for the queue it holds no lock on its own user, so the
/// account change that has the queue can go on.
#[tokio::test]
async fn a_write_waits_for_the_queue_before_it_locks_its_user() {
    for write in [Write::Page, Write::Sidebar, Write::HomePortal] {
        let pool = pool().await;
        let writer = operator(&pool).await;
        let mut account_change = hold_publication_queue(&pool).await;
        let pid = backend_pid(&mut account_change).await;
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

#[tokio::test]
async fn a_page_draft_is_saved_while_the_queue_is_held() {
    let pool = pool().await;
    let writer = operator(&pool).await;
    let draft = sakka_content::page_document::PageDraft {
        title: "Draft".into(),
        document: Default::default(),
        in_nav: false,
        nav_order: 0,
    };
    let mut held = hold_publication_queue(&pool).await;
    let pid = backend_pid(&mut held).await;
    let save = async {
        let begun = crate::pages::begin_draft_write(&pool, writer.grant())
            .await
            .unwrap();
        let crate::pages::BeginOperatorWrite::Granted(mut write) = begun else {
            panic!("the operator cannot write pages");
        };
        write
            .create_section("draft", &draft, "blank-sections")
            .await
            .unwrap();
        let saved = write.save_draft("draft", &draft, 0).await.unwrap();
        assert!(saved.is_some());
        write.commit().await.unwrap();
    };
    tokio::select! {
        () = save => {}
        () = wait_until_blocked_by(&pool, pid) => panic!("the draft waited for the queue"),
    }
    drop(held);
    cleanup(pool).await;
}

/// Finish the publication `id` while another transaction holds `space`, as a
/// change of its policies and of who may read a draft do. Those then lock the
/// build state or the post, so the publication must not hold either row while
/// it waits for the space.
pub(super) async fn finishes_behind_its_space(pool: &crate::Pool, space: &str, id: &str) {
    let mut change = crate::begin_write(pool).await.unwrap();
    let locked = crate::grant_authority::lock_space(&mut change, space).await;
    assert!(locked.unwrap().is_some());
    let pid = backend_pid(&mut change).await;
    let mut finishing = {
        let (pool, id) = (pool.clone(), id.to_owned());
        tokio::spawn(async move { crate::publications::succeed(&pool, &id).await.map(|_| ()) })
    };
    tokio::select! {
        () = wait_until_blocked_by(pool, pid) => {}
        done = &mut finishing => panic!("the publication did not wait for the space: {done:?}"),
    }
    for shared in [
        "SELECT 1 FROM public_build_state FOR UPDATE NOWAIT",
        "SELECT 1 FROM posts FOR UPDATE NOWAIT",
    ] {
        let free = sqlx::query(shared).execute(&mut **change).await;
        assert!(
            free.is_ok(),
            "the waiting publication holds a row of `{shared}`: {free:?}"
        );
    }
    change.commit().await.unwrap();
    tokio::time::timeout(HANG_LIMIT, finishing)
        .await
        .expect("the publication ends")
        .unwrap()
        .expect("the publication succeeds");
}

#[tokio::test]
async fn a_page_publication_waits_for_its_space_before_it_changes_the_build_state() {
    let pool = pool().await;
    seed(&pool).await;
    let page = space_write(&pool, "game")
        .await
        .create_space_page(&sakka_content::space_page::SpacePageDraft::blank(
            "Characters",
            "characters",
        ))
        .await
        .unwrap();
    let op = space_write(&pool, "game")
        .await
        .enqueue_space_page_publication(page.key.as_str(), 1, "page-request")
        .await
        .unwrap()
        .unwrap();
    crate::publications::start(&pool, &op.id, "generation")
        .await
        .unwrap();
    finishes_behind_its_space(&pool, "game", &op.id).await;
    cleanup(pool).await;
}
