//! The steps around a page preview's render: its theme files, the library
//! media pass and the stored entry. They count against the preview slots, and
//! a browser that disconnects does not free a slot whose work still runs.

use super::support::{DEFAULT_THEME, Instance};
use crate::api::auth::AuthUser;
use crate::api::preview_handler::{store_section_preview_html, store_section_preview_render};
use crate::mutation_store::ReadGate;
use sakka_content::render::library_media;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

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
            let rendering = store_section_preview_render(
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
            tokio::pin!(rendering);
            let first_poll =
                std::future::poll_fn(|cx| std::task::Poll::Ready(rendering.as_mut().poll(cx)))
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

#[test]
fn a_rendered_preview_keeps_its_slot_until_the_entry_is_stored() {
    one_blocking_thread().block_on(async {
        let (instance, user, sources) = instance().await;
        let account = user.id;
        let slots = &instance.state.preview_slots;
        let _other = slots.try_acquire(account).unwrap();
        let permit = slots.try_acquire(account).unwrap();
        let store = instance.state.preview_store.lock().await;
        let (started, rendering) = tokio::sync::oneshot::channel();
        let state = Arc::clone(&instance.state);
        let request = tokio::spawn(async move {
            let render = move || {
                let _ = started.send(());
                Ok(String::from("<p>Lantern</p>"))
            };
            store_section_preview_render(
                &state,
                render,
                vec![],
                DEFAULT_THEME,
                &user,
                sources,
                permit,
            )
            .await
        });
        rendering.await.unwrap();
        // Runs only after the render's own blocking job has ended.
        tokio::task::spawn_blocking(|| ()).await.unwrap();
        assert!(
            slots.try_acquire(account).is_none(),
            "the slot was freed before the preview was stored"
        );
        drop(store);
        request.await.unwrap().unwrap();
        assert!(slots.try_acquire(account).is_some());
    });
}

/// The library media pass over a page that costs it at least a second, and how
/// long the runtime thread was held meanwhile, against the cost of the pass.
#[tokio::test]
async fn finishing_a_large_preview_leaves_the_runtime_thread_free() {
    const TICK: Duration = Duration::from_millis(10);
    let (instance, user, sources) = instance().await;
    let mut html = library_media::LIBRARY_ALT.to_owned();
    html.push_str(&"<a>".repeat(64 * 1024));
    let cost = loop {
        let started = Instant::now();
        std::hint::black_box(library_media::apply_to_html(
            &html,
            &library_media::MediaAddresses::default(),
            &HashMap::new(),
        ));
        let cost = started.elapsed();
        if cost >= Duration::from_secs(1) {
            break cost;
        }
        html.push_str(&html.clone());
    };
    let done = Arc::new(AtomicBool::new(false));
    let ticker = tokio::spawn({
        let done = Arc::clone(&done);
        async move {
            let mut longest = Duration::ZERO;
            while !done.load(Ordering::Acquire) {
                let slept = Instant::now();
                tokio::time::sleep(TICK).await;
                longest = longest.max(slept.elapsed().saturating_sub(TICK));
            }
            longest
        }
    });
    let permit = instance.state.preview_slots.try_acquire(user.id).unwrap();
    store_section_preview_html(
        &instance.state,
        html,
        vec![],
        DEFAULT_THEME,
        &user,
        sources,
        permit,
    )
    .await
    .unwrap();
    done.store(true, Ordering::Release);
    let held = ticker.await.unwrap();
    assert!(
        held < cost / 2,
        "the runtime thread was held for {held:?}; the media pass takes {cost:?}"
    );
}
