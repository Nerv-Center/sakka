//! The steps around a page preview's render: its theme files, the library
//! media pass and the stored entry. They count against the preview slots, and
//! a browser that disconnects does not free a slot whose work still runs.

use super::support::{DEFAULT_THEME, Instance};
use crate::api::auth::AuthUser;
use crate::api::preview_handler::store_section_preview_render;
use crate::mutation_store::ReadGate;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// A runtime whose blocking jobs run one after another.
fn one_blocking_thread() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .expect("runtime")
}

async fn instance() -> (Instance, AuthUser, Arc<ReadGate>) {
    let instance = Instance::build().await;
    instance.install_default_theme();
    let user = AuthUser {
        id: instance.author_id,
        username: "rb-author".into(),
        role: "user".into(),
    };
    let sources =
        crate::mutation_store::recovery::read(&instance.state.project_dir, &instance.state.pool)
            .await
            .unwrap();
    (instance, user, Arc::new(sources))
}

#[test]
fn a_disconnect_while_theme_files_are_prepared_keeps_the_slot_until_they_are_done() {
    one_blocking_thread().block_on(async {
        let (instance, user, sources) = instance().await;
        let slots = &instance.state.preview_slots;
        let _other = slots.try_acquire(user.id).unwrap();
        let permit = slots.try_acquire(user.id).unwrap();
        let rendered = Arc::new(AtomicBool::new(false));
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let held = tokio::task::spawn_blocking(move || wait.recv());
        {
            let rendered = Arc::clone(&rendered);
            let request = store_section_preview_render(
                &instance.state,
                move || {
                    rendered.store(true, Ordering::Release);
                    Ok(String::new())
                },
                vec![],
                DEFAULT_THEME,
                &user,
                sources,
                permit,
            );
            tokio::pin!(request);
            let first_poll =
                std::future::poll_fn(|cx| std::task::Poll::Ready(request.as_mut().poll(cx)))
                    .await;
            assert!(first_poll.is_pending());
        }
        assert!(
            slots.try_acquire(user.id).is_none(),
            "the disconnect freed the slot while theme files were still being prepared"
        );
        release.send(()).unwrap();
        held.await.unwrap().unwrap();
        tokio::time::timeout(Duration::from_secs(60), async {
            while slots.try_acquire(user.id).is_none() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the finished preparation frees its slot");
        assert!(!rendered.load(Ordering::Acquire));
    });
}
