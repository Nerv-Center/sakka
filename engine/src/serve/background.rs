//! Scheduled publication, file watching and bounded maintenance jobs.

use crate::serve::*;
use std::path::Path;

pub(super) fn start(
    state: &Arc<AppState>,
    project_dir: &Path,
    pool: &db::Pool,
    watch: bool,
    variant_cache_max_bytes: u64,
) {
    // Set up file watcher
    if watch {
        let proj = project_dir.to_path_buf();
        let queue = state.build_queue.clone();
        let watcher_pool = pool.clone();
        let handle = tokio::runtime::Handle::current();
        std::thread::spawn(move || {
            if let Err(e) = crate::watcher::watch_and_rebuild(&proj, queue, watcher_pool, handle) {
                tracing::error!("File watcher error: {}", e);
            }
        });
    }

    // Scheduled post checker: every 60s, publish due scheduled posts
    {
        let proj = project_dir.to_path_buf();
        let queue = state.build_queue.clone();
        let sched_pool = pool.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(60));
            interval.tick().await; // skip immediate first tick
            loop {
                interval.tick().await;
                let proj2 = proj.clone();
                let count = tokio::task::spawn_blocking(move || {
                    crate::watcher::clear_due_publish_at(&proj2)
                })
                .await
                .ok()
                .flatten();
                if let Some(count) = count {
                    sakka_git::try_commit_async(
                        proj.clone(),
                        format!("Publish {} scheduled post(s)", count),
                    )
                    .await;
                    tracing::info!("Published {} scheduled post(s), rebuilding...", count);
                    match queue.build().await {
                        Ok(report) => {
                            tracing::info!("Scheduled rebuild complete.");
                            for ex in &report.theme_exclusions {
                                tracing::warn!(
                                    "Scheduled rebuild: theme '{}' excluded ({})",
                                    ex.theme,
                                    ex.reason
                                );
                            }
                            let content_dir = proj.join("content");
                            if let Err(e) =
                                db::posts::sync_from_dir(&sched_pool, &content_dir).await
                            {
                                tracing::warn!("DB sync after scheduled rebuild failed: {}", e);
                            }
                        }
                        Err(e) => tracing::error!("Scheduled rebuild failed: {}", e),
                    }
                }
            }
        });
    }

    // Hourly cleanup of expired/stale data.
    {
        let cleanup_pool = pool.clone();
        // Variant-cache eviction inputs. `media_backends` values are Arcs, so
        // this clone is cheap; the ceiling is a plain u64 (0 = unlimited).
        let variant_backends = state.media_backends.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(3600));
            interval.tick().await; // skip immediate first tick
            loop {
                interval.tick().await;
                if let Err(e) = db::sessions::delete_expired(&cleanup_pool).await {
                    tracing::warn!("Session cleanup error: {e}");
                }
                if let Err(e) =
                    db::investigations::cleanup(&cleanup_pool, chrono::Utc::now().timestamp()).await
                {
                    tracing::warn!("Investigation cleanup error: {e}");
                }
                if let Err(e) = db::invitations::delete_expired(&cleanup_pool).await {
                    tracing::warn!("Invitation cleanup error: {e}");
                }
                if let Err(e) = db::api_tokens::delete_expired(&cleanup_pool).await {
                    tracing::warn!("API token cleanup error: {e}");
                }
                // Honeypot retention: drop entries not seen in 30 days.
                if let Err(e) = db::honeypot::delete_older_than(&cleanup_pool, 30).await {
                    tracing::warn!("Honeypot cleanup error: {e}");
                }
                // Variant-cache retention: cap the regenerable .variants/
                // outputs so they can't fill the disk unbounded. 0 = unlimited
                // (skip). Only the local backend evicts; S3 backends no-op.
                if variant_cache_max_bytes > 0 {
                    for (name, backend) in variant_backends.iter() {
                        match backend
                            .enforce_variant_budget(variant_cache_max_bytes)
                            .await
                        {
                            Ok(r) if r.evicted_files > 0 => tracing::info!(
                                "Variant cache '{name}': evicted {} file(s) ({} bytes); \
                                     was {} bytes, ceiling {} bytes",
                                r.evicted_files,
                                r.evicted_bytes,
                                r.total_before,
                                variant_cache_max_bytes,
                            ),
                            Ok(_) => {}
                            Err(e) => {
                                tracing::warn!("Variant cache eviction error on '{name}': {e}")
                            }
                        }
                    }
                }
            }
        });
    }

    // Every 10 minutes: evict stale in-memory state entries.
    // - WebAuthn challenges: 5-minute TTL
    // - OIDC flow states: 5-minute TTL
    // - OIDC exchange codes: 60-second TTL
    // - MFA pending states: 5-minute TTL
    // - TOTP setup pending: 10-minute TTL
    // - Login backoff: 30-minute expiry
    {
        let reg_states = state.webauthn_reg_states.clone();
        let auth_states = state.webauthn_auth_states.clone();
        let oidc_states = state.oidc_states.clone();
        let exchange_codes = state.oidc_exchange_codes.clone();
        let mfa_pending = state.mfa_pending.clone();
        let totp_pending = state.totp_pending.clone();
        let preview_store = state.preview_store.clone();
        let session_cache = state.session_cache.clone();
        let login_backoff = state.login_backoff.clone();
        // Clone the lock handle, not its contents — the checker can be
        // swapped by a settings change between ticks, so it's re-read
        // fresh inside the loop rather than captured once here.
        let ip_reputation = state.ip_reputation.clone();
        let cleanup_pool = pool.clone();
        let cleanup_fw_pool = state.firewall_pool.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(600));
            interval.tick().await; // skip immediate first tick
            loop {
                interval.tick().await;
                let now = std::time::Instant::now();
                let cutoff_5m = now.checked_sub(Duration::from_secs(300)).unwrap_or(now);
                let cutoff_10m = now.checked_sub(Duration::from_secs(600)).unwrap_or(now);
                let cutoff_60s = now.checked_sub(Duration::from_secs(60)).unwrap_or(now);
                reg_states
                    .lock()
                    .await
                    .retain(|_, state| state.created_at > cutoff_5m);
                auth_states
                    .lock()
                    .await
                    .retain(|_, state| state.created_at > cutoff_5m);
                oidc_states
                    .lock()
                    .await
                    .retain(|_, (_, ts)| *ts > cutoff_5m);
                exchange_codes
                    .lock()
                    .await
                    .retain(|_, (_, _, ts, _)| *ts > cutoff_60s);
                mfa_pending
                    .lock()
                    .await
                    .retain(|_, challenge| challenge.created_at > cutoff_5m);
                totp_pending
                    .lock()
                    .await
                    .retain(|_, (_, ts)| *ts > cutoff_10m);
                preview_store
                    .lock()
                    .await
                    .retain(|_, entry| entry.created_at > cutoff_60s);
                session_cache.sweep_expired().await;
                login_backoff.sweep_expired();
                // Refresh block lists (each internally rate-limited). Re-read
                // the checker on every tick — clone out, drop the guard,
                // then use it — so a runtime swap takes effect immediately.
                let checker = ip_reputation.read().await.clone();
                if let Some(checker) = checker {
                    // `refresh_lists` is a plain blocking call (`mamori`
                    // has no tokio dependency) — most ticks are a fast no-op
                    // because each list rate-limits itself internally (Tor:
                    // hourly, VPN: every 6h, sooner after a failed download), but
                    // when a window is open this
                    // is a real synchronous HTTP fetch. Run it on the blocking
                    // pool so it can't stall this task's tokio worker thread;
                    // `checker` is an `Arc`, so it moves into the closure
                    // outright. A panic just skips this tick — the lists keep
                    // whatever they already had, and the next tick tries again.
                    if let Err(e) =
                        tokio::task::spawn_blocking(move || checker.refresh_lists()).await
                    {
                        tracing::warn!("IP reputation list refresh task panicked: {e}");
                    }
                }

                // Retention cleanup: audit log (90 days), connection log (30 days)
                // Runs every 10 minutes but only deletes old data — cheap no-op
                // when nothing qualifies.
                let _ = sakka_db::audit::delete_older_than(&cleanup_pool, 90).await;
                let _ = sakka_db::firewall::delete_log_older_than(&cleanup_fw_pool, 30).await;
            }
        });

        // Refresh crawler cache: instant on PG (LISTEN/NOTIFY), 60s poll on SQLite.
        // Admin settings writes reload it themselves; this is the fallback.
        {
            let cache = state.crawler_cache.clone();
            let cache_pool = pool.clone();
            #[cfg(feature = "postgres")]
            tokio::spawn(async move {
                let channels = &[
                    db::notify::channels::SETTINGS,
                    db::notify::channels::HONEYPOT,
                ];
                match db::notify::subscribe(&cache_pool, channels).await {
                    Ok(mut listener) => loop {
                        match listener.recv().await {
                            Ok(_) => CrawlerCache::refresh(&cache, &cache_pool).await,
                            Err(e) => {
                                tracing::warn!("Crawler cache LISTEN error: {e}, retrying in 5s");
                                tokio::time::sleep(Duration::from_secs(5)).await;
                            }
                        }
                    },
                    Err(e) => {
                        tracing::error!(
                            "PG LISTEN failed for crawler cache, falling back to polling: {e}"
                        );
                        let mut interval = tokio::time::interval(Duration::from_secs(60));
                        interval.tick().await;
                        loop {
                            interval.tick().await;
                            CrawlerCache::refresh(&cache, &cache_pool).await;
                        }
                    }
                }
            });
            #[cfg(feature = "sqlite")]
            tokio::spawn(async move {
                let mut interval = tokio::time::interval(Duration::from_secs(60));
                interval.tick().await;
                loop {
                    interval.tick().await;
                    CrawlerCache::refresh(&cache, &cache_pool).await;
                }
            });
        }

        // Refresh firewall cache: instant on PG (LISTEN/NOTIFY), 60s poll on SQLite
        {
            let fw_cache = state.firewall_cache.clone();
            let fw_pool = state.firewall_pool.clone();
            #[cfg(feature = "postgres")]
            tokio::spawn(async move {
                let channels = &[db::notify::channels::FIREWALL];
                match db::notify::subscribe(&fw_pool, channels).await {
                    Ok(mut listener) => loop {
                        match listener.recv().await {
                            Ok(_) => {
                                let mut cache = fw_cache.write().await;
                                match db::firewall::FirewallSnapshot::load(&fw_pool).await {
                                    Ok(fresh) => *cache = fresh,
                                    Err(e) => tracing::warn!("Firewall cache refresh failed: {e}"),
                                }
                            }
                            Err(e) => {
                                tracing::warn!("Firewall cache LISTEN error: {e}, retrying in 5s");
                                tokio::time::sleep(Duration::from_secs(5)).await;
                            }
                        }
                    },
                    Err(e) => {
                        tracing::error!(
                            "PG LISTEN failed for firewall cache, falling back to polling: {e}"
                        );
                        let mut interval = tokio::time::interval(Duration::from_secs(60));
                        interval.tick().await;
                        loop {
                            interval.tick().await;
                            let mut cache = fw_cache.write().await;
                            match db::firewall::FirewallSnapshot::load(&fw_pool).await {
                                Ok(fresh) => *cache = fresh,
                                Err(e) => tracing::warn!("Firewall cache refresh failed: {e}"),
                            }
                        }
                    }
                }
            });
            #[cfg(feature = "sqlite")]
            tokio::spawn(async move {
                let mut interval = tokio::time::interval(Duration::from_secs(60));
                interval.tick().await;
                loop {
                    interval.tick().await;
                    let mut cache = fw_cache.write().await;
                    match db::firewall::FirewallSnapshot::load(&fw_pool).await {
                        Ok(fresh) => *cache = fresh,
                        Err(e) => tracing::warn!("Firewall cache refresh failed: {e}"),
                    }
                }
            });
        }

        // Flush pending block-occurrence deltas to the firewall DB every
        // 30s. Draining (not snapshotting) means each occurrence is
        // drained exactly once, as a per-(ip, reason) delta, regardless
        // of how many ticks its dashboard event survives afterward. A
        // drained entry whose write fails is re-queued (`BlockLog::
        // requeue`) instead of dropped, so a DB hiccup delays a flush
        // rather than losing it.
        // Clone the lock handle, not its contents — re-read fresh each
        // tick so a runtime checker swap (and its fresh block log) takes
        // effect immediately instead of only after this task is restarted.
        let flush_checker = state.ip_reputation.clone();
        let flush_pool = state.firewall_pool.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(30));
            interval.tick().await; // skip immediate first tick
            loop {
                interval.tick().await;
                let checker = flush_checker.read().await.clone();
                if let Some(checker) = checker {
                    let mut failed = Vec::new();
                    for pending in checker.block_log.drain_pending() {
                        let result = sakka_db::firewall::log_block(
                            &flush_pool,
                            &pending.ip,
                            pending.reason.as_str(),
                            pending.score.map(|s| s as i64),
                            pending.provider,
                            pending.country.as_deref(),
                            pending.occurrences,
                        )
                        .await;
                        if result.is_err() {
                            failed.push(pending);
                        }
                    }
                    if !failed.is_empty() {
                        tracing::warn!(
                            "firewall flush: {} block-event write(s) failed, re-queued for next tick",
                            failed.len()
                        );
                        checker.block_log.requeue(failed);
                    }
                }
            }
        });
    }
}
