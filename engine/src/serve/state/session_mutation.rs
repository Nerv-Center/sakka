//! Host database mutations use the shared cancellation-safe completion path.
use crate::serve::SessionCache;
use std::{future::Future, sync::Arc};

impl SessionCache {
    pub async fn revoke_user_after<T, F>(
        self: &Arc<Self>,
        user_id: i64,
        mutation: F,
    ) -> anyhow::Result<T>
    where
        T: Send + 'static,
        F: Future<Output = anyhow::Result<T>> + Send + 'static,
    {
        self.inner
            .invalidate_where_after(move |user| user.id == user_id, mutation)
            .await?
    }
    pub async fn revoke_token_after<T, F>(
        self: &Arc<Self>,
        token_hash: String,
        mutation: F,
    ) -> anyhow::Result<T>
    where
        T: Send + 'static,
        F: Future<Output = anyhow::Result<T>> + Send + 'static,
    {
        self.inner
            .invalidate_token_after(token_hash, mutation)
            .await?
    }
}
