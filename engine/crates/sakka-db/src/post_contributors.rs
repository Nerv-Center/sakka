//! Per-post contributor tracking.
//!
//! Identities are federation-style `user@host` strings.  Local users carry an
//! integer `user_id` FK to `users.id`; git-only authors observed via log scan
//! have `user_id = NULL`.  The same identity editing the same post repeatedly
//! upserts a single row with a fixed `first_seen`, monotonically advancing
//! `last_seen`, and an incrementing `edit_count`.

use super::Pool;
use anyhow::Result;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ContributorRow {
    pub space: String,
    pub category: String,
    pub slug: String,
    pub identity: String,
    pub user_id: Option<i64>,
    pub display_name: Option<String>,
    pub first_seen: i64,
    pub last_seen: i64,
    pub edit_count: i64,
}

/// Record an edit from a web-UI user.  Inserts a new row or upserts an
/// existing one, incrementing `edit_count` by 1 and advancing `last_seen`.
/// `first_seen` is fixed on insert and never moves forward.  `user_id` is
/// never demoted from `Some` to `None` (a local user identity stays anchored
/// even if a later call passes `None`).
pub async fn record_edit(
    pool: &Pool,
    space: &str,
    category: &str,
    slug: &str,
    identity: &str,
    user_id: Option<i64>,
    display_name: Option<&str>,
    now: i64,
) -> Result<()> {
    // `now` is bound twice (positions $7 and $8) — the SQLite dialect adapter
    // rewrites every `$N` to a fresh positional `?`, so re-using the same
    // placeholder number across positions does not re-use the same bind slot.
    // Binding twice keeps the query portable across SQLite and PostgreSQL.
    sqlx::query(crate::sq(
        "INSERT INTO post_contributors
            (space, category, slug, identity, user_id, display_name,
             first_seen, last_seen, edit_count)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 1)
         ON CONFLICT(space, category, slug, identity) DO UPDATE SET
           last_seen    = excluded.last_seen,
           edit_count   = post_contributors.edit_count + 1,
           display_name = COALESCE(excluded.display_name, post_contributors.display_name),
           user_id      = COALESCE(post_contributors.user_id, excluded.user_id)",
    ))
    .bind(space)
    .bind(category)
    .bind(slug)
    .bind(identity)
    .bind(user_id)
    .bind(display_name)
    .bind(now)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// Record edits aggregated from a git-log scan.  The caller passes
/// `(first_seen, last_seen, count)` already aggregated over commits.  Unlike
/// `record_edit`, the upsert uses min/max semantics so re-running sync is
/// idempotent: observing the same commits twice does not double-count.
///
/// `CASE WHEN` is used instead of `MIN(a, b)` / `MAX(a, b)` because PostgreSQL
/// has those only as aggregates, not as 2-arg scalars (Postgres scalars are
/// `LEAST` / `GREATEST`).  SQLite has both, but `CASE` is portable across
/// both dialects without dialect-specific rewriting.
pub async fn record_edit_from_git(
    pool: &Pool,
    space: &str,
    category: &str,
    slug: &str,
    identity: &str,
    display_name: Option<&str>,
    first_seen: i64,
    last_seen: i64,
    count: i64,
) -> Result<()> {
    sqlx::query(crate::sq(
        "INSERT INTO post_contributors
            (space, category, slug, identity, user_id, display_name,
             first_seen, last_seen, edit_count)
         VALUES ($1, $2, $3, $4, NULL, $5, $6, $7, $8)
         ON CONFLICT(space, category, slug, identity) DO UPDATE SET
           first_seen   = CASE WHEN excluded.first_seen < post_contributors.first_seen
                               THEN excluded.first_seen
                               ELSE post_contributors.first_seen END,
           last_seen    = CASE WHEN excluded.last_seen > post_contributors.last_seen
                               THEN excluded.last_seen
                               ELSE post_contributors.last_seen END,
           edit_count   = CASE WHEN excluded.edit_count > post_contributors.edit_count
                               THEN excluded.edit_count
                               ELSE post_contributors.edit_count END,
           display_name = COALESCE(excluded.display_name, post_contributors.display_name)",
    ))
    .bind(space)
    .bind(category)
    .bind(slug)
    .bind(identity)
    .bind(display_name)
    .bind(first_seen)
    .bind(last_seen)
    .bind(count)
    .execute(pool)
    .await?;
    Ok(())
}

/// All contributors for one post, most-recent-edit first.
pub async fn list_for_post(
    pool: &Pool,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<Vec<ContributorRow>> {
    let rows = sqlx::query_as::<_, ContributorRow>(crate::sq(
        "SELECT space, category, slug, identity, user_id, display_name,
                   first_seen, last_seen, edit_count
            FROM post_contributors
            WHERE space = $1 AND category = $2 AND slug = $3
            ORDER BY last_seen DESC, edit_count DESC",
    ))
    .bind(space)
    .bind(category)
    .bind(slug)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// All posts a single identity has contributed to, most-recent-edit first.
pub async fn list_for_identity(pool: &Pool, identity: &str) -> Result<Vec<ContributorRow>> {
    let rows = sqlx::query_as::<_, ContributorRow>(crate::sq(
        "SELECT space, category, slug, identity, user_id, display_name,
                   first_seen, last_seen, edit_count
            FROM post_contributors
            WHERE identity = $1
            ORDER BY last_seen DESC, edit_count DESC",
    ))
    .bind(identity)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::pool as test_database;

    /// Insert a user and return its auto-assigned id.  Tests bind real user
    /// ids because `post_contributors.user_id REFERENCES users(id)` is enforced
    /// by `PRAGMA foreign_keys=ON` in `init_in_memory`.
    async fn make_user(pool: &Pool, username: &str) -> i64 {
        crate::users::create(pool, username, "$2b$hash", crate::users::Role::User)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn record_edit_inserts_new_row() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;
        record_edit(
            &pool,
            "docs",
            "general",
            "intro",
            "alice@example.com",
            Some(uid),
            Some("Alice"),
            1000,
        )
        .await
        .unwrap();
        let rows = list_for_post(&pool, "docs", "general", "intro")
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].identity, "alice@example.com");
        assert_eq!(rows[0].user_id, Some(uid));
        assert_eq!(rows[0].first_seen, 1000);
        assert_eq!(rows[0].last_seen, 1000);
        assert_eq!(rows[0].edit_count, 1);
    }

    #[tokio::test]
    async fn record_edit_increments_count_on_repeat() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;
        record_edit(
            &pool,
            "docs",
            "general",
            "intro",
            "alice@example.com",
            Some(uid),
            Some("Alice"),
            1000,
        )
        .await
        .unwrap();
        record_edit(
            &pool,
            "docs",
            "general",
            "intro",
            "alice@example.com",
            Some(uid),
            Some("Alice"),
            2000,
        )
        .await
        .unwrap();
        let rows = list_for_post(&pool, "docs", "general", "intro")
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].first_seen, 1000,
            "first_seen should never move forward"
        );
        assert_eq!(rows[0].last_seen, 2000, "last_seen should advance");
        assert_eq!(rows[0].edit_count, 2);
    }

    #[tokio::test]
    async fn record_edit_keeps_existing_display_name_when_new_is_null() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;
        record_edit(
            &pool,
            "docs",
            "general",
            "intro",
            "alice@example.com",
            Some(uid),
            Some("Alice Smith"),
            1000,
        )
        .await
        .unwrap();
        record_edit(
            &pool,
            "docs",
            "general",
            "intro",
            "alice@example.com",
            Some(uid),
            None,
            2000,
        )
        .await
        .unwrap();
        let rows = list_for_post(&pool, "docs", "general", "intro")
            .await
            .unwrap();
        assert_eq!(rows[0].display_name.as_deref(), Some("Alice Smith"));
    }

    #[tokio::test]
    async fn record_edit_never_demotes_user_id_to_null() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;
        record_edit(
            &pool,
            "docs",
            "general",
            "intro",
            "alice@example.com",
            Some(uid),
            Some("Alice"),
            1000,
        )
        .await
        .unwrap();
        record_edit(
            &pool,
            "docs",
            "general",
            "intro",
            "alice@example.com",
            None,
            Some("Alice"),
            2000,
        )
        .await
        .unwrap();
        let rows = list_for_post(&pool, "docs", "general", "intro")
            .await
            .unwrap();
        assert_eq!(
            rows[0].user_id,
            Some(uid),
            "user_id must never be demoted to NULL"
        );
    }

    #[tokio::test]
    async fn record_edit_from_git_uses_min_first_max_last_max_count() {
        let pool = test_database().await;
        record_edit_from_git(
            &pool,
            "docs",
            "general",
            "intro",
            "bob@external.com",
            Some("Bob"),
            1000,
            2000,
            2,
        )
        .await
        .unwrap();
        record_edit_from_git(
            &pool,
            "docs",
            "general",
            "intro",
            "bob@external.com",
            Some("Bob"),
            500,
            2000,
            3,
        )
        .await
        .unwrap();
        let rows = list_for_post(&pool, "docs", "general", "intro")
            .await
            .unwrap();
        assert_eq!(rows[0].first_seen, 500);
        assert_eq!(rows[0].last_seen, 2000);
        assert_eq!(rows[0].edit_count, 3);
    }

    #[tokio::test]
    async fn list_for_post_returns_ordered_by_last_seen_desc() {
        let pool = test_database().await;
        let alice = make_user(&pool, "alice").await;
        let bob = make_user(&pool, "bob").await;
        let carol = make_user(&pool, "carol").await;
        record_edit(
            &pool,
            "docs",
            "general",
            "intro",
            "alice@example.com",
            Some(alice),
            Some("Alice"),
            1000,
        )
        .await
        .unwrap();
        record_edit(
            &pool,
            "docs",
            "general",
            "intro",
            "bob@example.com",
            Some(bob),
            Some("Bob"),
            3000,
        )
        .await
        .unwrap();
        record_edit(
            &pool,
            "docs",
            "general",
            "intro",
            "carol@example.com",
            Some(carol),
            Some("Carol"),
            2000,
        )
        .await
        .unwrap();
        let rows = list_for_post(&pool, "docs", "general", "intro")
            .await
            .unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].identity, "bob@example.com", "most recent first");
        assert_eq!(rows[1].identity, "carol@example.com", "second most recent");
        assert_eq!(rows[2].identity, "alice@example.com", "oldest last");
    }

    #[tokio::test]
    async fn list_for_identity_returns_all_posts_a_user_has_edited() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;
        record_edit(
            &pool,
            "docs",
            "general",
            "intro",
            "alice@example.com",
            Some(uid),
            Some("Alice"),
            1000,
        )
        .await
        .unwrap();
        record_edit(
            &pool,
            "docs",
            "general",
            "deep-dive",
            "alice@example.com",
            Some(uid),
            Some("Alice"),
            2000,
        )
        .await
        .unwrap();
        record_edit(
            &pool,
            "blog",
            "tech",
            "post1",
            "alice@example.com",
            Some(uid),
            Some("Alice"),
            3000,
        )
        .await
        .unwrap();
        let rows = list_for_identity(&pool, "alice@example.com").await.unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].slug, "post1");
        assert_eq!(rows[1].slug, "deep-dive");
        assert_eq!(rows[2].slug, "intro");
    }
}
