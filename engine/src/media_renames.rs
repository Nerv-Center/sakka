//! The media files that are being renamed, so that no post that names one is
//! queued for publication before its texts have the new name.
//!
//! A rename holds its old names from before it looks for waiting publications
//! until the posts are rewritten. A publisher passes the held names to the
//! admission, which refuses a post that names one of them.
//!
//! A publisher that read the names just before a rename added its own could
//! still commit after the rename looked. [`MediaRenames::publishing`] therefore
//! holds a lock, shared among publishers, from reading the names until the
//! queue transaction has ended, and [`MediaRenames::hold`] takes the lock
//! exclusively while it adds names. Every publication admitted before that is
//! committed and visible to the rename, and every later one sees the names.
//!
//! The lock comes after the project gate and before any database lock: the
//! write queue of SQLite, the publication queue lock of PostgreSQL. So:
//! - take [`MediaRenames::publishing`] before the transaction begins, at most
//!   once in a task, and wait for nothing but the database while holding it;
//! - call [`MediaRenames::hold`] with no transaction, claim lease or project
//!   gate held. It releases the lock before it returns.
//!
//! A held name stops publications in every space, so whoever calls
//! [`MediaRenames::hold`] has checked that the caller may move the files.
//!
//! The names are in the memory of this server only. A publication that another
//! server on the same project queues during a rename here is not refused, and a
//! server that stops during a rename forgets them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tokio::sync::{RwLock, RwLockReadGuard};

#[derive(Default)]
pub(crate) struct MediaRenames {
    admissions: RwLock<()>,
    /// How many renames hold each name.
    names: Mutex<HashMap<String, usize>>,
}

impl MediaRenames {
    /// Hold `names` until the returned guard is dropped. Waits for the
    /// publications that are being queued. The caller may move these files.
    pub(crate) async fn hold(self: &Arc<Self>, names: &[String]) -> HeldNames {
        let _alone = self.admissions.write().await;
        let mut held = self.lock();
        for name in names {
            *held.entry(name.clone()).or_default() += 1;
        }
        HeldNames {
            renames: self.clone(),
            names: names.to_vec(),
        }
    }

    /// Read the held names for a publication. No name is added until the
    /// returned guard is dropped, which must be after its transaction ended.
    pub(crate) async fn publishing(&self) -> Publishing<'_> {
        let shared = self.admissions.read().await;
        Publishing {
            names: self.lock().keys().cloned().collect(),
            _shared: shared,
        }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, usize>> {
        self.names.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The old names of one rename, see [`MediaRenames::hold`].
pub(crate) struct HeldNames {
    renames: Arc<MediaRenames>,
    names: Vec<String>,
}

impl Drop for HeldNames {
    fn drop(&mut self) {
        let mut held = self.renames.lock();
        for name in &self.names {
            if let Some(count) = held.get_mut(name) {
                *count -= 1;
                if *count == 0 {
                    held.remove(name);
                }
            }
        }
    }
}

/// See [`MediaRenames::publishing`].
pub(crate) struct Publishing<'a> {
    names: Vec<String>,
    _shared: RwLockReadGuard<'a, ()>,
}

impl Publishing<'_> {
    pub(crate) fn names(&self) -> &[String] {
        &self.names
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sakka_db::test_support::HANG_LIMIT;

    async fn names(renames: &MediaRenames) -> Vec<String> {
        renames.publishing().await.names().to_vec()
    }

    #[tokio::test]
    async fn a_name_held_twice_is_free_after_both_are_dropped() {
        let renames = Arc::new(MediaRenames::default());
        let first = renames.hold(&["a.png".into(), "a.png".into()]).await;
        let second = renames.hold(&["a.png".into()]).await;
        drop(first);
        assert_eq!(names(&renames).await, ["a.png"]);
        drop(second);
        assert!(names(&renames).await.is_empty());
    }

    /// Also when the rename panics, and one that stops waiting adds nothing.
    #[tokio::test]
    async fn a_rename_that_ends_early_leaves_no_name() {
        let renames = Arc::new(MediaRenames::default());
        let owned = renames.clone();
        let panicked = tokio::spawn(async move {
            let _held = owned.hold(&["a.png".into()]).await;
            panic!("the rename failed");
        });
        assert!(panicked.await.unwrap_err().is_panic());
        assert!(names(&renames).await.is_empty());

        let publishing = renames.publishing().await;
        let names_b = ["b.png".to_owned()];
        let waiting = renames.hold(&names_b);
        let waited = tokio::time::timeout(std::time::Duration::from_millis(50), waiting).await;
        assert!(waited.is_err(), "a publication was being queued");
        drop(publishing);
        assert!(names(&renames).await.is_empty());
    }

    #[tokio::test]
    async fn a_name_is_added_once_the_publications_before_it_are_queued() {
        let renames = Arc::new(MediaRenames::default());
        let publishing = renames.publishing().await;
        let owned = renames.clone();
        let rename = tokio::spawn(async move { owned.hold(&["a.png".into()]).await });
        tokio::task::yield_now().await;
        assert!(publishing.names().is_empty());
        assert!(!rename.is_finished());
        drop(publishing);
        let _held = tokio::time::timeout(HANG_LIMIT, rename)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(names(&renames).await, ["a.png"]);
    }
}
