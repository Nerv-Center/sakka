//! Draft sharing: per-user explicit read access to a draft post.
//!
//! A `post_shares` row grants the named user read-only visibility of a
//! specific post regardless of its `visibility` / `draft` flags. Rows are
//! added by the post's author via the editor UI and removed on publish
//! or explicit revocation.

use super::Pool;
use anyhow::Result;

/// Share a draft post with a specific user.
pub async fn add(
    pool: &Pool,
    space_slug: &str,
    category_slug: &str,
    post_slug: &str,
    user_id: i64,
) -> Result<()> {
    sqlx::query(crate::sq(
        "INSERT INTO post_shares (space_slug, category_slug, post_slug, user_id)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (space_slug, category_slug, post_slug, user_id) DO NOTHING",
    ))
    .bind(space_slug)
    .bind(category_slug)
    .bind(post_slug)
    .bind(user_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Revoke a share for a specific user.
pub async fn remove(
    pool: &Pool,
    space_slug: &str,
    category_slug: &str,
    post_slug: &str,
    user_id: i64,
) -> Result<()> {
    sqlx::query(crate::sq(
        "DELETE FROM post_shares
         WHERE space_slug = $1 AND category_slug = $2 AND post_slug = $3 AND user_id = $4",
    ))
    .bind(space_slug)
    .bind(category_slug)
    .bind(post_slug)
    .bind(user_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Returns true when `user_id` has an explicit share for this post.
pub async fn is_shared_with(
    pool: &Pool,
    space_slug: &str,
    category_slug: &str,
    post_slug: &str,
    user_id: i64,
) -> Result<bool> {
    let row: (i64,) = sqlx::query_as(crate::sq(
        "SELECT COUNT(*) FROM post_shares
         WHERE space_slug = $1 AND category_slug = $2 AND post_slug = $3 AND user_id = $4",
    ))
    .bind(space_slug)
    .bind(category_slug)
    .bind(post_slug)
    .bind(user_id)
    .fetch_one(pool)
    .await?;
    Ok(row.0 > 0)
}

/// Batch sibling of [`is_shared_with`].  Returns every `(category_slug,
/// post_slug)` pair within `space_slug` that is explicitly shared with
/// `user_id`.  One query regardless of how many posts the caller is checking —
/// callers test set membership instead of calling `is_shared_with` per post,
/// collapsing an N-query loop into a single lookup.
pub async fn shared_keys_for_user(
    pool: &Pool,
    space_slug: &str,
    user_id: i64,
) -> Result<std::collections::HashSet<(String, String)>> {
    let rows: Vec<(String, String)> = sqlx::query_as(crate::sq(
        "SELECT category_slug, post_slug FROM post_shares
         WHERE space_slug = $1 AND user_id = $2",
    ))
    .bind(space_slug)
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().collect())
}

/// Remove all shares for a post (e.g. when it is published).
pub async fn remove_all_for_post(
    pool: &Pool,
    space_slug: &str,
    category_slug: &str,
    post_slug: &str,
) -> Result<()> {
    sqlx::query(crate::sq(
        "DELETE FROM post_shares
         WHERE space_slug = $1 AND category_slug = $2 AND post_slug = $3",
    ))
    .bind(space_slug)
    .bind(category_slug)
    .bind(post_slug)
    .execute(pool)
    .await?;
    Ok(())
}

/// List the users a post is explicitly shared with, for the author's share UI.
pub async fn list_users_for_post(
    pool: &Pool,
    space_slug: &str,
    category_slug: &str,
    post_slug: &str,
) -> Result<Vec<(i64, String)>> {
    let rows: Vec<(i64, String)> = sqlx::query_as(crate::sq(
        "SELECT ps.user_id, u.username
         FROM post_shares ps
         JOIN users u ON u.id = ps.user_id
         WHERE ps.space_slug = $1 AND ps.category_slug = $2 AND ps.post_slug = $3
         ORDER BY u.username",
    ))
    .bind(space_slug)
    .bind(category_slug)
    .bind(post_slug)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::pool as test_database;

    async fn setup() -> Pool {
        test_database().await
    }

    async fn make_user(pool: &Pool, username: &str) -> i64 {
        crate::users::create(pool, username, "$2b$hash", crate::users::Role::User)
            .await
            .unwrap()
    }

    async fn make_post(pool: &Pool, space: &str, category: &str, slug: &str, user_id: i64) {
        // Insert the space and category so FK constraints pass.
        let _ = sqlx::query(
            "INSERT OR IGNORE INTO spaces (slug, name, visibility) VALUES (?, ?, 'public')",
        )
        .bind(space)
        .bind(space)
        .execute(pool)
        .await;
        let _ =
            sqlx::query("INSERT OR IGNORE INTO categories (space, slug, name) VALUES (?, ?, ?)")
                .bind(space)
                .bind(category)
                .bind(category)
                .execute(pool)
                .await;
        crate::posts::upsert(
            pool,
            &crate::posts::PostRow {
                space: space.into(),
                category: category.into(),
                slug: slug.into(),
                title: "Test".into(),
                date: "2026-01-01".into(),
                summary: None,
                draft: true,
                sticky: false,
                visibility: sakka_content::content::post_visibility::PostVisibility::Private,
                publish_at: None,
                content_type: "note".into(),
                parent_category: None,
                parent_slug: None,
                tags: "[]".into(),
                file_mtime: 0,
                author_id: Some(user_id),
                license: None,
                cover: None,
            },
        )
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn add_and_check_shared() {
        let pool = setup().await;
        let uid = make_user(&pool, "alice").await;
        make_post(&pool, "notes", "general", "my-draft", uid).await;

        assert!(
            !is_shared_with(&pool, "notes", "general", "my-draft", uid)
                .await
                .unwrap()
        );
        add(&pool, "notes", "general", "my-draft", uid)
            .await
            .unwrap();
        assert!(
            is_shared_with(&pool, "notes", "general", "my-draft", uid)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn add_is_idempotent() {
        let pool = setup().await;
        let uid = make_user(&pool, "bob").await;
        make_post(&pool, "notes", "general", "draft2", uid).await;

        add(&pool, "notes", "general", "draft2", uid).await.unwrap();
        add(&pool, "notes", "general", "draft2", uid).await.unwrap(); // no error
        assert!(
            is_shared_with(&pool, "notes", "general", "draft2", uid)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn remove_revokes_access() {
        let pool = setup().await;
        let uid = make_user(&pool, "carol").await;
        make_post(&pool, "notes", "general", "draft3", uid).await;

        add(&pool, "notes", "general", "draft3", uid).await.unwrap();
        remove(&pool, "notes", "general", "draft3", uid)
            .await
            .unwrap();
        assert!(
            !is_shared_with(&pool, "notes", "general", "draft3", uid)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn remove_all_for_post_clears_shares() {
        let pool = setup().await;
        let u1 = make_user(&pool, "u1").await;
        let u2 = make_user(&pool, "u2").await;
        make_post(&pool, "notes", "general", "shared-post", u1).await;

        add(&pool, "notes", "general", "shared-post", u1)
            .await
            .unwrap();
        add(&pool, "notes", "general", "shared-post", u2)
            .await
            .unwrap();

        remove_all_for_post(&pool, "notes", "general", "shared-post")
            .await
            .unwrap();

        assert!(
            !is_shared_with(&pool, "notes", "general", "shared-post", u1)
                .await
                .unwrap()
        );
        assert!(
            !is_shared_with(&pool, "notes", "general", "shared-post", u2)
                .await
                .unwrap()
        );
    }

    /// The batched lookup must return exactly the `(category, slug)` pairs
    /// shared with the given user in the given space — agreeing with N
    /// individual `is_shared_with` calls, and correctly scoped so that other
    /// users' shares and other spaces' shares are excluded.  Locks the
    /// contract that replaces the per-post N+1 in the post-list handlers.
    #[tokio::test]
    async fn shared_keys_for_user_is_scoped_and_complete() {
        let pool = setup().await;
        let me = make_user(&pool, "me").await;
        let other = make_user(&pool, "other").await;

        make_post(&pool, "notes", "general", "a", me).await;
        make_post(&pool, "notes", "general", "b", me).await;
        make_post(&pool, "notes", "recipes", "c", me).await;
        make_post(&pool, "blog", "general", "d", me).await;

        // Shared with me: notes/general/a, notes/recipes/c.
        add(&pool, "notes", "general", "a", me).await.unwrap();
        add(&pool, "notes", "recipes", "c", me).await.unwrap();
        // Noise: a share for another user, and one in another space.
        add(&pool, "notes", "general", "b", other).await.unwrap();
        add(&pool, "blog", "general", "d", me).await.unwrap();

        let keys = shared_keys_for_user(&pool, "notes", me).await.unwrap();

        assert_eq!(keys.len(), 2, "only my shares in `notes`");
        assert!(keys.contains(&("general".to_string(), "a".to_string())));
        assert!(keys.contains(&("recipes".to_string(), "c".to_string())));
        assert!(
            !keys.contains(&("general".to_string(), "b".to_string())),
            "other user's share excluded"
        );
        assert!(
            !keys.contains(&("general".to_string(), "d".to_string())),
            "other space's share excluded"
        );

        // Equivalence with per-post `is_shared_with`.
        for (cat, slug) in [("general", "a"), ("recipes", "c")] {
            assert_eq!(
                keys.contains(&(cat.to_string(), slug.to_string())),
                is_shared_with(&pool, "notes", cat, slug, me).await.unwrap(),
            );
        }
    }

    /// A user with no shares gets an empty set.
    #[tokio::test]
    async fn shared_keys_for_user_empty_when_none() {
        let pool = setup().await;
        let uid = make_user(&pool, "lonely").await;
        make_post(&pool, "notes", "general", "x", uid).await;
        let keys = shared_keys_for_user(&pool, "notes", uid).await.unwrap();
        assert!(keys.is_empty());
    }

    #[tokio::test]
    async fn list_users_for_post_returns_shared_usernames_ordered() {
        let pool = setup().await;
        let author = make_user(&pool, "author").await;
        let alice = make_user(&pool, "alice").await;
        let bob = make_user(&pool, "bob").await;
        make_post(&pool, "notes", "general", "draft", author).await;

        add(&pool, "notes", "general", "draft", bob).await.unwrap();
        add(&pool, "notes", "general", "draft", alice)
            .await
            .unwrap();

        let users = list_users_for_post(&pool, "notes", "general", "draft")
            .await
            .unwrap();
        let names: Vec<&str> = users.iter().map(|(_, n)| n.as_str()).collect();
        assert_eq!(
            names,
            vec!["alice", "bob"],
            "shared users listed, ordered by username"
        );
    }
}
