//! Draft sharing: per-user explicit read access to a draft post.
//!
//! A `post_shares` row grants the named user read-only visibility of a
//! specific draft regardless of its visibility flag. Only current authors
//! may grant shares; published posts do not consume them. Publishing and
//! explicit revocation remove the grants.

use super::Pool;
use anyhow::Result;

/// Result of an author-checked share grant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthorShareOutcome {
    Granted,
    CredentialRevoked,
    PostUnavailable,
}

/// Hold the author, space and post rows in that order for a share mutation.
/// The same check guards both granting and removing a draft reader.
async fn check_current_author(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    author_id: i64,
    presenting_hash: &str,
    space_slug: &str,
    category_slug: &str,
    post_slug: &str,
) -> Result<std::result::Result<(), AuthorShareOutcome>> {
    if !crate::users::lock_active_credential(tx, author_id, presenting_hash).await? {
        return Ok(Err(AuthorShareOutcome::CredentialRevoked));
    }
    let Some(visibility) = crate::grant_authority::lock_space(tx, space_slug).await? else {
        return Ok(Err(AuthorShareOutcome::PostUnavailable));
    };
    if !matches!(visibility.as_str(), "public" | "unlisted") {
        let member: Option<i64> = sqlx::query_scalar(crate::sq(
            "SELECT CAST(1 AS BIGINT) FROM space_permissions
             WHERE user_id=$1 AND space_slug=$2
               AND role IN ('reader','author','editor','space-admin','admin') LIMIT 1",
        ))
        .bind(author_id)
        .bind(space_slug)
        .fetch_optional(&mut **tx)
        .await?;
        if member.is_none() {
            return Ok(Err(AuthorShareOutcome::PostUnavailable));
        }
    }
    #[cfg(feature = "postgres")]
    let post_sql = "SELECT author_id FROM posts WHERE space=$1 AND category=$2 AND slug=$3 AND draft=TRUE FOR UPDATE";
    #[cfg(feature = "sqlite")]
    let post_sql =
        "SELECT author_id FROM posts WHERE space=$1 AND category=$2 AND slug=$3 AND draft=TRUE";
    let post_author: Option<Option<i64>> = sqlx::query_scalar(crate::sq(post_sql))
        .bind(space_slug)
        .bind(category_slug)
        .bind(post_slug)
        .fetch_optional(&mut **tx)
        .await?;
    if post_author != Some(Some(author_id)) {
        return Ok(Err(AuthorShareOutcome::PostUnavailable));
    }
    Ok(Ok(()))
}

/// Grant a draft share only while the presenting credential and authorship
/// remain current. The user, space, and post locks serialize revocation,
/// private-space membership changes, and post ownership changes with the grant.
pub async fn add_if_current_author(
    pool: &Pool,
    author_id: i64,
    presenting_hash: &str,
    space_slug: &str,
    category_slug: &str,
    post_slug: &str,
    target_id: i64,
) -> Result<AuthorShareOutcome> {
    let mut tx = crate::begin_write(pool).await?;
    if let Err(denied) = check_current_author(
        &mut tx,
        author_id,
        presenting_hash,
        space_slug,
        category_slug,
        post_slug,
    )
    .await?
    {
        return Ok(denied);
    }
    sqlx::query(crate::sq(
        "INSERT INTO post_shares (space_slug, category_slug, post_slug, user_id)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (space_slug, category_slug, post_slug, user_id) DO NOTHING",
    ))
    .bind(space_slug)
    .bind(category_slug)
    .bind(post_slug)
    .bind(target_id)
    .execute(&mut **tx)
    .await?;
    tx.commit().await?;
    Ok(AuthorShareOutcome::Granted)
}

/// Remove a named reader only while the presenting credential and authorship
/// remain current. A missing target is an authorized no-op.
pub async fn remove_if_current_author(
    pool: &Pool,
    author_id: i64,
    presenting_hash: &str,
    space_slug: &str,
    category_slug: &str,
    post_slug: &str,
    target_id: Option<i64>,
) -> Result<AuthorShareOutcome> {
    let mut tx = crate::begin_write(pool).await?;
    if let Err(denied) = check_current_author(
        &mut tx,
        author_id,
        presenting_hash,
        space_slug,
        category_slug,
        post_slug,
    )
    .await?
    {
        return Ok(denied);
    }
    if let Some(target_id) = target_id {
        sqlx::query(crate::sq(
            "DELETE FROM post_shares
             WHERE space_slug=$1 AND category_slug=$2 AND post_slug=$3 AND user_id=$4",
        ))
        .bind(space_slug)
        .bind(category_slug)
        .bind(post_slug)
        .bind(target_id)
        .execute(&mut **tx)
        .await?;
    }
    tx.commit().await?;
    Ok(AuthorShareOutcome::Granted)
}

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
        "SELECT share.category_slug, share.post_slug FROM post_shares share
         JOIN posts p ON p.space = share.space_slug
           AND p.category = share.category_slug AND p.slug = share.post_slug
         WHERE share.space_slug = $1 AND share.user_id = $2 AND p.draft = TRUE",
    ))
    .bind(space_slug)
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().collect())
}

/// Revoke draft shares within the transaction that publishes the post.
pub async fn remove_all_for_post_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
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
    .execute(&mut **tx)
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
        sqlx::query(crate::sq(
            "INSERT INTO spaces (slug, name, visibility) VALUES ($1, $2, 'public')
             ON CONFLICT DO NOTHING",
        ))
        .bind(space)
        .bind(space)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(crate::sq(
            "INSERT INTO categories (space, slug, name) VALUES ($1, $2, $3)
             ON CONFLICT DO NOTHING",
        ))
        .bind(space)
        .bind(category)
        .bind(category)
        .execute(pool)
        .await
        .unwrap();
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

    async fn session_hash(pool: &Pool, user_id: i64, token: &str) -> String {
        crate::sessions::create(pool, token, user_id, 3600)
            .await
            .unwrap();
        sakka_auth::sha256_hex(token)
    }

    #[tokio::test]
    async fn author_share_commits_with_current_session() {
        let pool = setup().await;
        let author = make_user(&pool, "share-author").await;
        let recipient = make_user(&pool, "share-recipient").await;
        make_post(&pool, "notes", "general", "draft", author).await;
        let hash = session_hash(&pool, author, "current-share-session").await;
        assert_eq!(
            add_if_current_author(&pool, author, &hash, "notes", "general", "draft", recipient)
                .await
                .unwrap(),
            AuthorShareOutcome::Granted
        );
        assert!(
            is_shared_with(&pool, "notes", "general", "draft", recipient)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn author_cannot_grant_draft_share_to_published_private_post() {
        let pool = setup().await;
        let author = make_user(&pool, "published-author").await;
        let recipient = make_user(&pool, "published-recipient").await;
        make_post(&pool, "notes", "general", "published-private", author).await;
        sqlx::query(crate::sq(
            "UPDATE posts SET draft=FALSE WHERE space=$1 AND category=$2 AND slug=$3",
        ))
        .bind("notes")
        .bind("general")
        .bind("published-private")
        .execute(&pool)
        .await
        .unwrap();
        let hash = session_hash(&pool, author, "published-author-session").await;

        assert_eq!(
            add_if_current_author(
                &pool,
                author,
                &hash,
                "notes",
                "general",
                "published-private",
                recipient,
            )
            .await
            .unwrap(),
            AuthorShareOutcome::PostUnavailable,
            "published-private access must use the administrator grant path",
        );
        assert!(
            !is_shared_with(&pool, "notes", "general", "published-private", recipient)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn revoked_session_and_personal_token_cannot_grant_share() {
        let pool = setup().await;
        let author = make_user(&pool, "share-author").await;
        let recipient = make_user(&pool, "share-recipient").await;
        make_post(&pool, "notes", "general", "draft", author).await;
        let session = session_hash(&pool, author, "old-share-session").await;
        let token = sakka_auth::sha256_hex("old-share-api-token");
        crate::api_tokens::create(&pool, author, "share-token", &token, "user", None)
            .await
            .unwrap();
        crate::users::update_password_by_id(&pool, author, "new-password-hash")
            .await
            .unwrap();
        for hash in [&session, &token] {
            assert_eq!(
                add_if_current_author(&pool, author, hash, "notes", "general", "draft", recipient)
                    .await
                    .unwrap(),
                AuthorShareOutcome::CredentialRevoked
            );
        }
        assert!(
            !is_shared_with(&pool, "notes", "general", "draft", recipient)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn changed_author_cannot_grant_share() {
        let pool = setup().await;
        let author = make_user(&pool, "share-author").await;
        let replacement = make_user(&pool, "replacement-author").await;
        let recipient = make_user(&pool, "share-recipient").await;
        make_post(&pool, "notes", "general", "draft", author).await;
        let hash = session_hash(&pool, author, "share-session").await;
        sqlx::query(crate::sq(
            "UPDATE posts SET author_id=$1 WHERE space=$2 AND category=$3 AND slug=$4",
        ))
        .bind(replacement)
        .bind("notes")
        .bind("general")
        .bind("draft")
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(
            add_if_current_author(&pool, author, &hash, "notes", "general", "draft", recipient)
                .await
                .unwrap(),
            AuthorShareOutcome::PostUnavailable
        );
        assert!(
            !is_shared_with(&pool, "notes", "general", "draft", recipient)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn removed_private_space_member_cannot_grant_share() {
        let pool = setup().await;
        let author = make_user(&pool, "share-author").await;
        let recipient = make_user(&pool, "share-recipient").await;
        make_post(&pool, "notes", "general", "draft", author).await;
        let hash = session_hash(&pool, author, "private-share-session").await;
        sqlx::query(crate::sq(
            "UPDATE spaces SET visibility='private' WHERE slug=$1",
        ))
        .bind("notes")
        .execute(&pool)
        .await
        .unwrap();
        crate::permissions::set(&pool, author, "notes", "author")
            .await
            .unwrap();
        crate::permissions::delete(&pool, author, "notes")
            .await
            .unwrap();
        assert_eq!(
            add_if_current_author(&pool, author, &hash, "notes", "general", "draft", recipient)
                .await
                .unwrap(),
            AuthorShareOutcome::PostUnavailable
        );
        assert!(
            !is_shared_with(&pool, "notes", "general", "draft", recipient)
                .await
                .unwrap()
        );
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
    async fn remove_all_for_post_in_clears_shares() {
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

        let mut tx = crate::begin_write(&pool).await.unwrap();
        remove_all_for_post_in(&mut tx, "notes", "general", "shared-post")
            .await
            .unwrap();
        tx.commit().await.unwrap();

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
