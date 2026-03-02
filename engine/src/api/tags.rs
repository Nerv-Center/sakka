use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use serde::Serialize;

use crate::content::frontmatter::parse_frontmatter;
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
    let content_dir = state.project_dir.join("content");
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();

    if !content_dir.exists() {
        return Ok(Json(vec![]));
    }

    for sp_entry in std::fs::read_dir(&content_dir)? {
        let sp_entry = sp_entry?;
        let sp_path = sp_entry.path();
        if !sp_path.is_dir() {
            continue;
        }
        let space = sp_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("");
        if space.starts_with('.') {
            continue;
        }

        for cat_entry in std::fs::read_dir(&sp_path)? {
            let cat_entry = cat_entry?;
            let cat_path = cat_entry.path();
            if !cat_path.is_dir() {
                continue;
            }
            let category = cat_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("");
            if category.starts_with('.') || category.starts_with('_') {
                continue;
            }

            for file_entry in std::fs::read_dir(&cat_path)? {
                let file_entry = file_entry?;
                let path = file_entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("typ") {
                    continue;
                }

                let raw = std::fs::read_to_string(&path)?;
                if let Ok((fm, _)) = parse_frontmatter(&raw) {
                    for tag in fm.tags {
                        *counts.entry(tag).or_insert(0) += 1;
                    }
                }
            }
        }
    }

    let tags: Vec<TagInfo> = counts
        .into_iter()
        .map(|(name, count)| TagInfo { name, count })
        .collect();

    Ok(Json(tags))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media;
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
        let media_backend = media::create_backend(
            &crate::config::MediaConfig::default(),
            tmp,
        ).unwrap();
        let state = Arc::new(AppState {
            project_dir: tmp.to_path_buf(),
            output_dir: tmp.join("public"),
            api_token_hash: None,
            media_backend,
            rate_limiter: crate::rate_limit::RateLimiter::new(100, std::time::Duration::from_secs(60)),
            package_cache: Arc::new(crate::api::packages::PackageCache::new()),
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
        // BTreeMap sorts alphabetically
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
