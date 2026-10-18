//! Complete authentication mutations and cache revocation after request loss.
//! The task owns the database future; dropping its waiter does not cancel it.

use super::SessionCache;
use std::{future::Future, sync::Arc};

enum Target {
    User(i64),
    Token(String),
}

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
        self.finish_mutation(Target::User(user_id), mutation).await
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
        self.finish_mutation(Target::Token(token_hash), mutation)
            .await
    }

    async fn finish_mutation<T, F>(
        self: &Arc<Self>,
        target: Target,
        mutation: F,
    ) -> anyhow::Result<T>
    where
        T: Send + 'static,
        F: Future<Output = anyhow::Result<T>> + Send + 'static,
    {
        let cache = self.clone();
        tokio::spawn(async move {
            let result = mutation.await;
            // Revoke even on an error: a lost database response may conceal a
            // committed mutation. Generation changes reject stale lookups too.
            match target {
                Target::User(id) => cache.invalidate_user(id).await,
                Target::Token(hash) => cache.invalidate(&hash).await,
            }
            result
        })
        .await?
    }
}
