use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use serde::Serialize;

use crate::serve::AppState;

use super::ApiError;

#[derive(Serialize)]
pub struct TagInfo {
    pub name: String,
    pub count: usize,
}

pub async fn list(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<TagInfo>>, ApiError> {
    // Public endpoint: only aggregate tags from publicly visible posts/spaces.
    // Private-space tags must not leak to anonymous callers.
    let tags = sakka_db::posts::list_tags_public(&state.pool).await?;

    let result = tags
        .into_iter()
        .map(|(name, count)| TagInfo { name, count: count as usize })
        .collect();

    Ok(Json(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sakka_media as media;
    use tempfile::TempDir;

    fn setup_content(tmp: &std::path::Path, space: &str, category: &str, posts: &[(&str, &[&str])]) {
        let cat_dir = tmp.join("content").join(space).join(category);
        std::fs::create_dir_all(&cat_dir).unwrap();

        // Category config
        let config_path = cat_dir.join("_category.toml");
        std::fs::write(&config_path, format!("name = \"{}\"\n", category)).unwrap();

        for (slug, tags) in posts {
            let tag_strs: Vec<String> = tags.iter().map(|t| format!("\"{}\"", t)).collect();
            let content = format!(
                "---\ntitle = \"Test {}\"\ndate = \"2026-01-01\"\ntags = [{}]\n---\n\nHello\n",
                slug,
                tag_strs.join(", ")
            );
            std::fs::write(cat_dir.join(format!("{}.typ", slug)), content).unwrap();
        }
    }

    async fn call_list(tmp: &std::path::Path) -> Vec<TagInfo> {
        let pool = sakka_db::init_in_memory().await.expect("in-memory DB");
        let content_dir = tmp.join("content");
        sakka_db::posts::sync_from_dir(&pool, &content_dir)
            .await
            .expect("sync");

        let media_backends = media::create_backends(
            &sakka_content::config::MediaConfig::default(),
            tmp,
        ).unwrap();
        let default_backend = "local".to_string();
        let state = Arc::new(AppState {
            project_dir:       tmp.to_path_buf(),
            output_dir:        tmp.join("public"),
            api_token_hash:    None,
            instance_host:     None,
            share_secret:      "test-share-secret".into(),
            is_https:          false,
            media_backends,
            default_backend,
            rate_limiter:      sakka_security::rate_limit::RateLimiter::new(100, std::time::Duration::from_secs(60)),
            auth_rate_limiter:  sakka_security::rate_limit::RateLimiter::new(100, std::time::Duration::from_secs(60)),
            write_rate_limiter: sakka_security::rate_limit::RateLimiter::new(100, std::time::Duration::from_secs(60)),
            login_backoff:     Arc::new(sakka_security::login_backoff::LoginBackoff::new(std::time::Duration::from_secs(60), std::time::Duration::from_secs(1800), 100)),
            package_cache:     Arc::new(crate::api::packages::PackageCache::new()),
            session_cache:     Arc::new(crate::serve::SessionCache::new()),
            pool: pool.clone(),
            lsp_semaphore:     Arc::new(tokio::sync::Semaphore::new(5)),
            conversion_semaphore: Arc::new(tokio::sync::Semaphore::new(4)),
            lsp_tickets:       Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            webauthn: {
                let origin = url::Url::parse("http://localhost:8080").unwrap();
                Arc::new(
                    webauthn_rs::prelude::WebauthnBuilder::new("localhost", &origin)
                        .unwrap()
                        .rp_name("Sakka Test")
                        .build()
                        .unwrap(),
                )
            },
            webauthn_reg_states:  Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            webauthn_auth_states: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            oidc_providers:      Vec::new(),
            oidc_states:         Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            oidc_exchange_codes: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            mfa_pending:         Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            totp_pending:        Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            preview_store:       Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            ip_reputation:       None,
            firewall_pool:       sakka_db::firewall::init_in_memory().await.unwrap(),
            crawler_cache:       Arc::new(tokio::sync::RwLock::new(crate::serve::CrawlerCache {
                flags: sakka_security::crawlers::CrawlerFlags::from_policy(sakka_security::crawlers::CrawlerPolicy::Standard),
                honeypot_ips: Default::default(),
            })),
            firewall_cache:      Arc::new(tokio::sync::RwLock::new(sakka_db::firewall::FirewallSnapshot::empty())),
            commit_queue: sakka_git::CommitQueue::spawn(tmp.to_path_buf(), std::time::Duration::from_millis(10)),
            build_queue: crate::builder::BuildQueue::new(tmp.to_path_buf(), tmp.to_path_buf(), pool.clone()),
        });
        match list(State(state)).await {
            Ok(Json(tags)) => tags,
            Err(_) => panic!("list() returned an error"),
        }
    }

    #[tokio::test]
    async fn empty_content_returns_empty() {
        let tmp = TempDir::new().unwrap();
        let tags = call_list(tmp.path()).await;
        assert!(tags.is_empty());
    }

    #[tokio::test]
    async fn aggregates_tags_across_posts_and_spaces() {
        let tmp = TempDir::new().unwrap();
        setup_content(tmp.path(), "tech", "linux", &[
            ("wayland", &["wayland", "linux"]),
            ("systemd", &["linux", "init"]),
        ]);
        setup_content(tmp.path(), "cooking", "recipes", &[
            ("ramen", &["japanese", "soup"]),
            ("curry", &["japanese"]),
        ]);

        let tags = call_list(tmp.path()).await;

        assert_eq!(tags.len(), 5);
        // SQL ORDER BY value sorts alphabetically
        assert_eq!(tags[0].name, "init");
        assert_eq!(tags[0].count, 1);
        assert_eq!(tags[1].name, "japanese");
        assert_eq!(tags[1].count, 2);
        assert_eq!(tags[2].name, "linux");
        assert_eq!(tags[2].count, 2);
        assert_eq!(tags[3].name, "soup");
        assert_eq!(tags[3].count, 1);
        assert_eq!(tags[4].name, "wayland");
        assert_eq!(tags[4].count, 1);
    }

    #[tokio::test]
    async fn posts_with_no_tags_contribute_nothing() {
        let tmp = TempDir::new().unwrap();
        setup_content(tmp.path(), "misc", "general", &[
            ("empty", &[]),
            ("tagged", &["rust"]),
        ]);

        let tags = call_list(tmp.path()).await;

        assert_eq!(tags.len(), 1);
        assert_eq!(tags[0].name, "rust");
        assert_eq!(tags[0].count, 1);
    }
}
