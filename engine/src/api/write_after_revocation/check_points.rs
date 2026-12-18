//! Request-scoped check points placed after each authority decision.
//!
//! A check point is keyed by the test runtime and the acting username, so a
//! request sent by another account (for example the admin who performs a
//! revocation) never counts or pauses. An armed account counts every hit in
//! order; an attack arm also pauses at one hit number until resumed.

use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock, PoisonError},
};
use tokio::sync::oneshot;

type Key = (tokio::runtime::Id, String);

struct Arm {
    hits: Vec<&'static str>,
    pause_at: Option<usize>,
    started: Option<oneshot::Sender<(usize, &'static str)>>,
    resume: Option<oneshot::Receiver<()>>,
    /// The backend of the write transaction the account's request is held in,
    /// recorded by check_point_in_transaction.
    held_backend: Option<i32>,
}

static ARMS: OnceLock<Mutex<HashMap<Key, Arm>>> = OnceLock::new();

fn arms() -> std::sync::MutexGuard<'static, HashMap<Key, Arm>> {
    ARMS.get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

fn key(username: &str) -> Option<Key> {
    let handle = tokio::runtime::Handle::try_current().ok()?;
    Some((handle.id(), username.to_owned()))
}

/// Record that `username` passed the authority decision named by `label`.
/// Pauses when an attack arm for this account is waiting for this hit.
pub(crate) async fn check_point(label: &'static str, username: &str) {
    let Some(key) = key(username) else {
        return;
    };
    let pause = {
        let mut arms = arms();
        let Some(arm) = arms.get_mut(&key) else {
            return;
        };
        arm.hits.push(label);
        let hit = arm.hits.len() - 1;
        if arm.pause_at == Some(hit) {
            arm.started.take().zip(arm.resume.take()).map(|p| (hit, p))
        } else {
            None
        }
    };
    if let Some((hit, (started, resume))) = pause {
        let _ = started.send((hit, label));
        let _ = resume.await;
    }
}

/// [`check_point`] for a point inside the request's write transaction on
/// PostgreSQL. Records `backend`, the process running that transaction, on the
/// armed account before the hit is counted and before any pause.
#[cfg(feature = "postgres")]
pub(crate) async fn check_point_in_transaction(label: &'static str, username: &str, backend: i32) {
    if let Some(key) = key(username)
        && let Some(arm) = arms().get_mut(&key)
    {
        arm.held_backend = Some(backend);
    }
    check_point(label, username).await;
}

/// An installed arm. Dropping it removes the arm.
pub(in crate::api) struct Armed {
    key: Key,
}

impl Armed {
    /// Labels of every hit so far, in order.
    pub(in crate::api) fn hits(&self) -> Vec<&'static str> {
        arms()
            .get(&self.key)
            .map(|arm| arm.hits.clone())
            .unwrap_or_default()
    }

    /// The backend `check_point_in_transaction` last recorded for this
    /// account, if any.
    pub(super) fn held_backend(&self) -> Option<i32> {
        arms().get(&self.key).and_then(|arm| arm.held_backend)
    }
}

impl Drop for Armed {
    fn drop(&mut self) {
        arms().remove(&self.key);
    }
}

/// The two ends of a pause: "started" carries the hit number and label.
pub(in crate::api) struct Pause {
    pub(in crate::api) started: oneshot::Receiver<(usize, &'static str)>,
    pub(in crate::api) resume: oneshot::Sender<()>,
}

fn install(username: &str, pause_at: Option<usize>) -> (Armed, Option<Pause>) {
    let key = key(username).expect("check points are armed inside a tokio runtime");
    let (pause, started, resume) = match pause_at {
        Some(_) => {
            let (started_tx, started_rx) = oneshot::channel();
            let (resume_tx, resume_rx) = oneshot::channel();
            (
                Some(Pause {
                    started: started_rx,
                    resume: resume_tx,
                }),
                Some(started_tx),
                Some(resume_rx),
            )
        }
        None => (None, None, None),
    };
    let previous = arms().insert(
        key.clone(),
        Arm {
            hits: Vec::new(),
            pause_at,
            started,
            resume,
            held_backend: None,
        },
    );
    assert!(previous.is_none(), "account {username} is already armed");
    (Armed { key }, pause)
}

/// Count hits for `username` without pausing.
pub(in crate::api) fn count(username: &str) -> Armed {
    install(username, None).0
}

/// Count hits for `username` and pause at hit number `hit`.
pub(in crate::api) fn pause_at(username: &str, hit: usize) -> (Armed, Pause) {
    let (armed, pause) = install(username, Some(hit));
    (armed, pause.expect("pause channels"))
}

#[tokio::test]
async fn check_points_count_only_the_armed_account() {
    let armed = count("check-point-counted");
    check_point("first", "check-point-counted").await;
    check_point("ignored", "check-point-other").await;
    check_point("second", "check-point-counted").await;
    assert_eq!(armed.hits(), ["first", "second"]);
    drop(armed);
    check_point("after-drop", "check-point-counted").await;
    assert!(arms().keys().all(|(_, name)| name != "check-point-counted"));
}

#[tokio::test]
async fn check_point_pauses_at_the_armed_hit() {
    let (armed, pause) = pause_at("check-point-paused", 1);
    let task = tokio::spawn(async {
        check_point("zero", "check-point-paused").await;
        check_point("one", "check-point-paused").await;
        check_point("two", "check-point-paused").await;
    });
    let (hit, label) = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, pause.started)
        .await
        .unwrap()
        .unwrap();
    assert_eq!((hit, label), (1, "one"));
    assert!(!task.is_finished());
    pause.resume.send(()).unwrap();
    task.await.unwrap();
    assert_eq!(armed.hits(), ["zero", "one", "two"]);
}

#[cfg(feature = "postgres")]
#[tokio::test]
async fn check_point_in_transaction_records_the_backend_before_pausing() {
    let (armed, pause) = pause_at("check-point-backend", 0);
    let task = tokio::spawn(async {
        check_point_in_transaction("held", "check-point-backend", 4242).await;
    });
    let (hit, label) = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, pause.started)
        .await
        .unwrap()
        .unwrap();
    assert_eq!((hit, label), (0, "held"));
    assert_eq!(armed.held_backend(), Some(4242));
    pause.resume.send(()).unwrap();
    task.await.unwrap();
    assert_eq!(armed.hits(), ["held"]);
}
