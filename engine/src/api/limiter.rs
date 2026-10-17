//! Periodically reclaim idle client rate-limit buckets without resetting live budgets.

use std::{sync::Arc, time::Duration};

use governor::{clock::QuantaInstant, middleware::RateLimitingMiddleware};
use tower_governor::{governor::GovernorConfig, key_extractor::KeyExtractor};

const EVICTION_INTERVAL: Duration = Duration::from_secs(600);

fn evict_limiter<K: KeyExtractor, M: RateLimitingMiddleware<QuantaInstant>>(
    config: &GovernorConfig<K, M>,
) {
    let limiter = config.limiter();
    limiter.retain_recent();
    limiter.shrink_to_fit();
}

/// Reclaim inactive keys for one limiter every ten minutes.
pub(super) fn spawn_limiter_eviction<K, M>(config: Arc<GovernorConfig<K, M>>)
where
    K: KeyExtractor + Send + Sync + 'static,
    K::Key: Send + Sync + 'static,
    M: RateLimitingMiddleware<QuantaInstant> + Send + Sync + 'static,
{
    tokio::spawn(run_eviction(EVICTION_INTERVAL, move || {
        evict_limiter(&config)
    }));
}

async fn run_eviction<F>(period: Duration, maintenance: F)
where
    F: Fn() + Send + Sync + 'static,
{
    let maintenance = Arc::new(maintenance);
    let mut tick = tokio::time::interval(period);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        // Retention and shrinking scan/lock the full map. Keep that work off
        // Tokio workers, and await it so this limiter never overlaps scans.
        let maintenance = maintenance.clone();
        if let Err(error) = tokio::task::spawn_blocking(move || maintenance()).await {
            tracing::warn!(%error, "rate-limit maintenance failed");
        }
    }
}

#[cfg(test)]
mod tests;
