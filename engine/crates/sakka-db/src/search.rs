//! Full-text search abstraction.
//!
//! SQLite: queries the `posts_fts` FTS5 virtual table via MATCH.
//! PostgreSQL: queries the `search_vector` tsvector column via @@.

use super::{Pool, q};

/// A search result: post identity + title for display.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SearchResult {
    pub space: String,
    pub category: String,
    pub slug: String,
    pub title: String,
}

/// Sanitize a user query for SQLite FTS5 MATCH: wrap each word in double
/// quotes so FTS5 operators (`*`, `OR`, `AND`, `NOT`, `NEAR`, column
/// filters like `title:`) are treated as literal text.
#[cfg(feature = "sqlite")]
fn sanitize_fts5_query(q_str: &str) -> String {
    q_str
        .split_whitespace()
        .map(|word| {
            let clean: String = word.chars()
                .filter(|c| !matches!(c, '*' | '(' | ')' | ':' | '^' | '+' | '-' | '"'))
                .collect();
            format!("\"{}\"", clean)
        })
        .filter(|token| token != "\"\"")
        .collect::<Vec<_>>()
        .join(" ")
}

/// Search posts by a free-text query string.
///
/// Returns posts whose title or summary match, ordered by relevance.
/// Limited to `limit` results.
pub async fn search(pool: &Pool, query: &str, limit: i64) -> Result<Vec<SearchResult>, sqlx::Error> {
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }

    #[cfg(feature = "sqlite")]
    {
        let safe_query = sanitize_fts5_query(query);
        if safe_query.is_empty() {
            return Ok(Vec::new());
        }

        sqlx::query_as::<_, SearchResult>(
            &q("SELECT p.space, p.category, p.slug, p.title \
                FROM posts p \
                JOIN posts_fts f ON p.rowid = f.rowid \
                WHERE posts_fts MATCH $1 \
                LIMIT $2"),
        )
        .bind(&safe_query)
        .bind(limit)
        .fetch_all(pool)
        .await
    }

    #[cfg(feature = "postgres")]
    {
        sqlx::query_as::<_, SearchResult>(
            &q("SELECT space, category, slug, title \
                FROM posts \
                WHERE search_vector @@ plainto_tsquery('simple', $1) \
                ORDER BY ts_rank(search_vector, plainto_tsquery('simple', $1)) DESC \
                LIMIT $2"),
        )
        .bind(query)
        .bind(limit)
        .fetch_all(pool)
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::init_in_memory;

    #[tokio::test]
    async fn search_empty_query_returns_empty() {
        let pool = init_in_memory().await.unwrap();
        let results = search(&pool, "", 10).await.unwrap();
        assert!(results.is_empty());
    }

    #[tokio::test]
    async fn search_whitespace_returns_empty() {
        let pool = init_in_memory().await.unwrap();
        let results = search(&pool, "   ", 10).await.unwrap();
        assert!(results.is_empty());
    }

    #[tokio::test]
    async fn search_finds_by_title() {
        let pool = init_in_memory().await.unwrap();

        let row = crate::posts::PostRow {
            space: "blog".to_string(),
            category: "general".to_string(),
            slug: "searchable".to_string(),
            title: "UniqueSearchableTitle".to_string(),
            date: "2026-01-01".to_string(),
            summary: Some("A normal summary".to_string()),
            draft: false,
            sticky: false,
            visibility: "public".to_string(),
            publish_at: None,
            content_type: "post".to_string(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".to_string(),
            file_mtime: 1000,
            author_id: None,
            license: None,
            cover: None,
        };
        crate::posts::upsert(&pool, &row).await.unwrap();

        let results = search(&pool, "UniqueSearchableTitle", 10).await.unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].slug, "searchable");
        assert_eq!(results[0].space, "blog");
    }

    #[tokio::test]
    async fn search_finds_by_summary() {
        let pool = init_in_memory().await.unwrap();

        let row = crate::posts::PostRow {
            space: "wiki".to_string(),
            category: "docs".to_string(),
            slug: "findme".to_string(),
            title: "Normal Title".to_string(),
            date: "2026-01-01".to_string(),
            summary: Some("DistinctiveSummaryXyz".to_string()),
            draft: false,
            sticky: false,
            visibility: "public".to_string(),
            publish_at: None,
            content_type: "post".to_string(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".to_string(),
            file_mtime: 2000,
            author_id: None,
            license: None,
            cover: None,
        };
        crate::posts::upsert(&pool, &row).await.unwrap();

        let results = search(&pool, "DistinctiveSummaryXyz", 10).await.unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].slug, "findme");
    }

    #[tokio::test]
    async fn search_no_match_returns_empty() {
        let pool = init_in_memory().await.unwrap();

        let row = crate::posts::PostRow {
            space: "blog".to_string(),
            category: "general".to_string(),
            slug: "exists".to_string(),
            title: "Existing Post".to_string(),
            date: "2026-01-01".to_string(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: "public".to_string(),
            publish_at: None,
            content_type: "post".to_string(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".to_string(),
            file_mtime: 3000,
            author_id: None,
            license: None,
            cover: None,
        };
        crate::posts::upsert(&pool, &row).await.unwrap();

        let results = search(&pool, "CompletelyNonexistentTerm", 10).await.unwrap();
        assert!(results.is_empty());
    }

    // ── FTS5 sanitization ────────────────────────────────────────

    #[cfg(feature = "sqlite")]
    #[test]
    fn test_sanitize_fts5_strips_operators() {
        assert_eq!(
            super::sanitize_fts5_query("title:* OR secret"),
            "\"title\" \"OR\" \"secret\""
        );
    }

    #[cfg(feature = "sqlite")]
    #[test]
    fn test_sanitize_fts5_preserves_plain_words() {
        assert_eq!(
            super::sanitize_fts5_query("hello world"),
            "\"hello\" \"world\""
        );
    }

    #[cfg(feature = "sqlite")]
    #[test]
    fn test_sanitize_fts5_strips_all_special_chars() {
        // Input is nothing but special chars → empty result
        assert_eq!(
            super::sanitize_fts5_query("* ( ) : ^ + -"),
            ""
        );
    }

    #[cfg(feature = "sqlite")]
    #[test]
    fn test_sanitize_fts5_handles_near_and_prefix() {
        // "NEAR(a" is one whitespace token; parens are stripped, yielding "NEARa"
        // "b)" likewise becomes "b"
        assert_eq!(
            super::sanitize_fts5_query("NEAR(a b)"),
            "\"NEARa\" \"b\""
        );
    }

    #[tokio::test]
    async fn search_respects_limit() {
        let pool = init_in_memory().await.unwrap();

        for i in 0..5 {
            let row = crate::posts::PostRow {
                space: "blog".to_string(),
                category: "general".to_string(),
                slug: format!("post-{i}"),
                title: format!("CommonWord Post {i}"),
                date: "2026-01-01".to_string(),
                summary: None,
                draft: false,
                sticky: false,
                visibility: "public".to_string(),
                publish_at: None,
                content_type: "post".to_string(),
                parent_category: None,
                parent_slug: None,
                tags: "[]".to_string(),
                file_mtime: 1000 + i,
                author_id: None,
                license: None,
                cover: None,
            };
            crate::posts::upsert(&pool, &row).await.unwrap();
        }

        let results = search(&pool, "CommonWord", 3).await.unwrap();
        assert_eq!(results.len(), 3);
    }
}
