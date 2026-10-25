use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use serde::Serialize;

use crate::serve::AppState;

use super::ApiError;

#[derive(Serialize, schemars::JsonSchema)]
pub struct TagInfo {
    pub name: String,
    pub count: usize,
}

pub async fn list(State(state): State<Arc<AppState>>) -> Result<Json<Vec<TagInfo>>, ApiError> {
    // Public endpoint: only aggregate tags from posts in public spaces.
    // Tags of private and unlisted spaces must not reach anonymous callers.
    let tags = sakka_db::posts::list_tags_public(&state.pool).await?;

    let result = tags
        .into_iter()
        .map(|(name, count)| TagInfo {
            name,
            count: count as usize,
        })
        .collect();

    Ok(Json(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn setup_content(
        tmp: &std::path::Path,
        space: &str,
        category: &str,
        posts: &[(&str, &[&str])],
    ) {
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
        let pool = sakka_db::test_support::pool().await;
        let content_dir = tmp.join("content");
        if let Ok(spaces) = std::fs::read_dir(&content_dir) {
            for entry in spaces.flatten() {
                let slug = entry.file_name().to_string_lossy().into_owned();
                sqlx::query(sakka_db::sq(
                    "INSERT INTO spaces (slug, name, space_type, visibility)
                     VALUES ($1, $2, 'blog', 'public')",
                ))
                .bind(&slug)
                .bind(&slug)
                .execute(&pool)
                .await
                .unwrap();
            }
        }
        sakka_db::posts::sync_from_dir(&pool, &content_dir)
            .await
            .expect("sync");

        let state = Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await);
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
        setup_content(
            tmp.path(),
            "tech",
            "linux",
            &[
                ("wayland", &["wayland", "linux"]),
                ("systemd", &["linux", "init"]),
            ],
        );
        setup_content(
            tmp.path(),
            "cooking",
            "recipes",
            &[("ramen", &["japanese", "soup"]), ("curry", &["japanese"])],
        );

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
        setup_content(
            tmp.path(),
            "misc",
            "general",
            &[("empty", &[]), ("tagged", &["rust"])],
        );

        let tags = call_list(tmp.path()).await;

        assert_eq!(tags.len(), 1);
        assert_eq!(tags[0].name, "rust");
        assert_eq!(tags[0].count, 1);
    }
}
