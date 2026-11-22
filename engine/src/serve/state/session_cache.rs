//! Preserve Sakka cache entry points over one shared typed session store.
//! Account lookups stay in Sakka and are checked against its current database.
use crate::api::auth::AuthUser;
use kiban::session::{SessionCache as SharedCache, SessionGeneration};
use std::{sync::Arc, time::Duration};

/// Sakka's account/session adapter to the shared admission cache.
pub struct SessionCache {
    pub(super) inner: Arc<SharedCache<AuthUser>>,
}
impl SessionCache {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(SharedCache::new(Duration::from_secs(300))),
        }
    }
    #[cfg(test)]
    pub async fn get(&self, hash: &str) -> Option<AuthUser> {
        self.get_with_generation(hash).await.0
    }
    #[cfg(test)]
    pub async fn get_with_generation(&self, hash: &str) -> (Option<AuthUser>, SessionGeneration) {
        self.inner
            .get_with_generation(hash, sakka_content::dates::now_seconds())
            .await
    }
    /// The cache generation for `hash`, read before an authoritative
    /// credential lookup so a revocation that lands during it wins.
    pub async fn generation(&self, hash: &str) -> SessionGeneration {
        self.inner
            .get_with_generation(hash, sakka_content::dates::now_seconds())
            .await
            .1
    }
    pub async fn get_verified_with_generation(
        &self,
        pool: &sakka_db::Pool,
        token: &str,
        hash: &str,
    ) -> (Option<AuthUser>, SessionGeneration) {
        self.inner
            .get_verified_with_generation(
                hash,
                sakka_content::dates::now_seconds,
                |user| async move {
                    sakka_db::sessions::find_active_for_user(pool, token)
                        .await
                        .ok()
                        .flatten()
                        .is_some_and(|session| session.user_id == user.id)
                },
            )
            .await
    }
    #[cfg(test)]
    pub(super) async fn get_with_generation_at(
        &self,
        hash: &str,
        now: i64,
    ) -> (Option<AuthUser>, SessionGeneration) {
        self.inner.get_with_generation(hash, now).await
    }
    pub async fn insert_session_if_current(
        &self,
        hash: String,
        user: AuthUser,
        generation: SessionGeneration,
        expires_at: i64,
    ) -> bool {
        self.inner
            .insert_session_if_current(
                hash,
                user,
                generation,
                expires_at,
                sakka_content::dates::now_seconds(),
            )
            .await
    }
    #[cfg(test)]
    pub async fn insert_if_current(
        &self,
        hash: String,
        user: AuthUser,
        generation: SessionGeneration,
    ) -> bool {
        self.insert_session_if_current(hash, user, generation, i64::MAX)
            .await
    }
    #[cfg(test)]
    pub async fn insert(&self, hash: String, user: AuthUser) {
        let (_, generation) = self.get_with_generation(&hash).await;
        assert!(self.insert_if_current(hash, user, generation).await);
    }
    #[cfg(test)]
    pub async fn invalidate(&self, hash: &str) {
        self.inner.invalidate(hash).await;
    }
    #[cfg(test)]
    pub async fn invalidate_user(&self, user_id: i64) {
        self.inner
            .invalidate_where(move |user| user.id == user_id)
            .await;
    }
    pub async fn sweep_expired(&self) {
        self.inner
            .sweep_expired(sakka_content::dates::now_seconds())
            .await;
    }
    #[cfg(test)]
    pub(super) async fn hold_for_test(&self) -> impl Send + '_ {
        self.inner.hold_entries().await
    }
}
