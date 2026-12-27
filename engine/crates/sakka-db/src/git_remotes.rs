//! Stored Git remotes and transaction-scoped operator mutations.
//!
//! A remote row write holds the presenting operator's current credential and
//! assignment through commit. Git transport and network operations live above
//! this database module.

use super::{Db, Pool};
use crate::grant_authority::{GrantActor, GrantStatus};

/// Result of acquiring current operator authority for a remote row write.
pub enum BeginOperatorWrite {
    Granted(GitRemoteWrite),
    CredentialRevoked,
    AuthorityRevoked,
}

/// An operator-authorized remote writer that owns the write transaction.
pub struct GitRemoteWrite {
    tx: crate::WriteTransaction,
    /// The operator whose authority `begin_operator_write` checked; `None`
    /// for the instance token.
    actor: Option<i64>,
}

/// Lock and verify the operator before changing a remote row. Deleting a
/// remote changes every space that uses it, so this takes the publication
/// queue first; see [`crate::media::rename::Recording`].
pub async fn begin_operator_write(
    pool: &Pool,
    actor: GrantActor<'_>,
) -> anyhow::Result<BeginOperatorWrite> {
    let account = actor.account_id();
    let mut tx = crate::begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    match crate::grant_authority::current_operator(&mut tx, actor).await? {
        GrantStatus::Current => Ok(BeginOperatorWrite::Granted(GitRemoteWrite {
            tx,
            actor: account,
        })),
        GrantStatus::CredentialRevoked => Ok(BeginOperatorWrite::CredentialRevoked),
        GrantStatus::AuthorityRevoked => Ok(BeginOperatorWrite::AuthorityRevoked),
    }
}

impl GitRemoteWrite {
    /// Insert a remote while the operator authority lock is held, with its
    /// audit row.
    pub async fn insert(&mut self, row: &GitRemoteRow) -> anyhow::Result<()> {
        insert_in(&mut self.tx, row).await?;
        self.audit("git_remote.create", &row.codename).await
    }

    /// Update a remote while the operator authority lock is held, with its
    /// audit row.
    pub async fn update(&mut self, codename: &str, row: &GitRemoteRow) -> anyhow::Result<()> {
        update_in(&mut self.tx, codename, row).await?;
        self.audit("git_remote.update", codename).await
    }

    /// Write an audit row by the checked operator in this transaction.
    async fn audit(&mut self, action: &str, codename: &str) -> anyhow::Result<()> {
        crate::audit::log_in(
            &mut self.tx,
            self.actor,
            action,
            Some("git_remote"),
            Some(codename),
            None,
            None,
        )
        .await
    }

    /// Clear space assignments and remove a remote in one authorized write,
    /// with its audit row.
    pub async fn delete_and_unassign(&mut self, codename: &str) -> anyhow::Result<u64> {
        let cleared = sqlx::query(crate::sq(
            "UPDATE spaces SET git_remote = NULL WHERE git_remote = $1",
        ))
        .bind(codename)
        .execute(&mut **self.tx)
        .await?
        .rows_affected();
        sqlx::query(crate::sq("DELETE FROM git_remotes WHERE codename = $1"))
            .bind(codename)
            .execute(&mut **self.tx)
            .await?;
        self.audit("git_remote.delete", codename).await?;
        Ok(cleared)
    }

    /// Publish the remote row write and release the operator lock.
    pub async fn commit(self) -> Result<(), sqlx::Error> {
        self.tx.commit().await
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct GitRemoteRow {
    pub codename: String,
    pub remote_url: String,
    pub auth_method: String,
    pub username: String,
    pub token: String,
    pub created_at: i64,
    pub updated_at: i64,
}

pub async fn list(pool: &Pool) -> Result<Vec<GitRemoteRow>, sqlx::Error> {
    sqlx::query_as::<_, GitRemoteRow>(crate::sq(
        "SELECT codename, remote_url, auth_method, username, token,
                created_at, updated_at
         FROM git_remotes ORDER BY codename",
    ))
    .fetch_all(pool)
    .await
}

pub async fn get(pool: &Pool, codename: &str) -> Result<Option<GitRemoteRow>, sqlx::Error> {
    sqlx::query_as::<_, GitRemoteRow>(crate::sq(
        "SELECT codename, remote_url, auth_method, username, token,
                created_at, updated_at
         FROM git_remotes WHERE codename = $1",
    ))
    .bind(codename)
    .fetch_optional(pool)
    .await
}

/// Read a remote under the operator's authorized write.
pub async fn get_in(
    write: &mut crate::authorized::Authorized,
    codename: &str,
) -> Result<Option<GitRemoteRow>, sqlx::Error> {
    sqlx::query_as::<_, GitRemoteRow>(crate::sq(
        "SELECT codename, remote_url, auth_method, username, token,
                created_at, updated_at
         FROM git_remotes WHERE codename = $1",
    ))
    .bind(codename)
    .fetch_optional(&mut ***write.tx())
    .await
}

pub async fn insert(pool: &Pool, row: &GitRemoteRow) -> Result<(), sqlx::Error> {
    let mut tx = crate::begin_write(pool).await?;
    insert_in(&mut tx, row).await?;
    tx.commit().await
}

async fn insert_in(
    tx: &mut sqlx::Transaction<'_, Db>,
    row: &GitRemoteRow,
) -> Result<(), sqlx::Error> {
    sqlx::query(crate::sq(
        "INSERT INTO git_remotes (codename, remote_url, auth_method, username, token,
                created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    ))
    .bind(&row.codename)
    .bind(&row.remote_url)
    .bind(&row.auth_method)
    .bind(&row.username)
    .bind(&row.token)
    .bind(row.created_at)
    .bind(row.updated_at)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn update(pool: &Pool, codename: &str, row: &GitRemoteRow) -> Result<(), sqlx::Error> {
    let mut tx = crate::begin_write(pool).await?;
    update_in(&mut tx, codename, row).await?;
    tx.commit().await
}

async fn update_in(
    tx: &mut sqlx::Transaction<'_, Db>,
    codename: &str,
    row: &GitRemoteRow,
) -> Result<(), sqlx::Error> {
    sqlx::query(crate::sq(
        "UPDATE git_remotes SET remote_url = $1, auth_method = $2,
                username = $3, token = $4, updated_at = $5
         WHERE codename = $6",
    ))
    .bind(&row.remote_url)
    .bind(&row.auth_method)
    .bind(&row.username)
    .bind(&row.token)
    .bind(row.updated_at)
    .bind(codename)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn delete(pool: &Pool, codename: &str) -> Result<(), sqlx::Error> {
    sqlx::query(crate::sq("DELETE FROM git_remotes WHERE codename = $1"))
        .bind(codename)
        .execute(pool)
        .await?;
    Ok(())
}

/// List all remotes with their assigned space counts in a single query.
/// Avoids the N+1 pattern of calling assigned_space_count() per-row.
pub async fn list_with_counts(pool: &Pool) -> Result<Vec<(GitRemoteRow, i64)>, sqlx::Error> {
    // SQLx doesn't natively support FromRow for joined results with extra columns,
    // so we fetch raw rows and map manually.
    let rows =
        sqlx::query_as::<_, (String, String, String, String, String, i64, i64, i64)>(crate::sq(
            "SELECT gr.codename, gr.remote_url, gr.auth_method, gr.username, gr.token,
                gr.created_at, gr.updated_at, COUNT(s.slug) AS assigned_spaces
         FROM git_remotes gr
         LEFT JOIN spaces s ON s.git_remote = gr.codename
         GROUP BY gr.codename, gr.remote_url, gr.auth_method, gr.username, gr.token,
                  gr.created_at, gr.updated_at
         ORDER BY gr.codename",
        ))
        .fetch_all(pool)
        .await?;

    Ok(rows
        .into_iter()
        .map(
            |(
                codename,
                remote_url,
                auth_method,
                username,
                token,
                created_at,
                updated_at,
                count,
            )| {
                (
                    GitRemoteRow {
                        codename,
                        remote_url,
                        auth_method,
                        username,
                        token,
                        created_at,
                        updated_at,
                    },
                    count,
                )
            },
        )
        .collect())
}

/// Count how many spaces reference this codename.
pub async fn assigned_space_count(pool: &Pool, codename: &str) -> Result<i64, sqlx::Error> {
    let row: (i64,) = sqlx::query_as(crate::sq(
        "SELECT COUNT(*) FROM spaces WHERE git_remote = $1",
    ))
    .bind(codename)
    .fetch_one(pool)
    .await?;
    Ok(row.0)
}

/// Clear git_remote on all spaces that reference this codename.
/// Called before deleting a codename so spaces fall back to local-only.
pub async fn unassign_spaces(pool: &Pool, codename: &str) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(crate::sq(
        "UPDATE spaces SET git_remote = NULL WHERE git_remote = $1",
    ))
    .bind(codename)
    .execute(pool)
    .await?;
    Ok(result.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::pool as test_database;
    use sakka_content::content::space_visibility::SpaceVisibility;

    async fn setup() -> Pool {
        test_database().await
    }

    fn now() -> i64 {
        sakka_content::dates::now_seconds()
    }

    fn test_remote(codename: &str, url: &str) -> GitRemoteRow {
        let ts = now();
        GitRemoteRow {
            codename: codename.into(),
            remote_url: url.into(),
            auth_method: "none".into(),
            username: String::new(),
            token: String::new(),
            created_at: ts,
            updated_at: ts,
        }
    }

    #[tokio::test]
    async fn insert_and_get() {
        let pool = setup().await;
        let remote = test_remote("public", "https://codeberg.org/user/public.git");
        insert(&pool, &remote).await.unwrap();

        let fetched = get(&pool, "public").await.unwrap().unwrap();
        assert_eq!(fetched.codename, "public");
        assert_eq!(fetched.remote_url, "https://codeberg.org/user/public.git");
        assert_eq!(fetched.auth_method, "none");
    }

    #[tokio::test]
    async fn get_nonexistent_returns_none() {
        let pool = setup().await;
        assert!(get(&pool, "nope").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn list_returns_all_sorted() {
        let pool = setup().await;
        insert(
            &pool,
            &test_remote("private", "https://example.com/priv.git"),
        )
        .await
        .unwrap();
        insert(&pool, &test_remote("public", "https://example.com/pub.git"))
            .await
            .unwrap();

        let all = list(&pool).await.unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].codename, "private");
        assert_eq!(all[1].codename, "public");
    }

    #[tokio::test]
    async fn update_changes_fields() {
        let pool = setup().await;
        let mut remote = test_remote("public", "https://old-url.com/repo.git");
        insert(&pool, &remote).await.unwrap();

        remote.remote_url = "https://new-url.com/repo.git".into();
        remote.auth_method = "token".into();
        remote.username = "deploy".into();
        remote.token = "ghp_secret".into();
        remote.updated_at = now();
        update(&pool, "public", &remote).await.unwrap();

        let fetched = get(&pool, "public").await.unwrap().unwrap();
        assert_eq!(fetched.remote_url, "https://new-url.com/repo.git");
        assert_eq!(fetched.auth_method, "token");
        assert_eq!(fetched.username, "deploy");
        assert_eq!(fetched.token, "ghp_secret");
    }

    #[tokio::test]
    async fn delete_removes_remote() {
        let pool = setup().await;
        insert(
            &pool,
            &test_remote("public", "https://example.com/repo.git"),
        )
        .await
        .unwrap();

        delete(&pool, "public").await.unwrap();
        assert!(get(&pool, "public").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn duplicate_codename_fails() {
        let pool = setup().await;
        insert(&pool, &test_remote("public", "https://example.com/a.git"))
            .await
            .unwrap();
        let result = insert(&pool, &test_remote("public", "https://example.com/b.git")).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn assigned_space_count_works() {
        let pool = setup().await;
        insert(
            &pool,
            &test_remote("public", "https://example.com/repo.git"),
        )
        .await
        .unwrap();

        let mut space = crate::spaces::SpaceRow {
            slug: "blog".into(),
            name: "Blog".into(),
            description: None,
            theme: None,
            space_type: "blog".into(),
            layout: None,
            sections_json: None,
            cover: None,
            cover_remix_id: None,
            visibility: SpaceVisibility::Public,
            default_visibility: None,
            default_license: None,
            sort_order: 0,
            backend_name: None,
            git_remote: Some("public".into()),
            cover_video: None,
            card_label: None,
            accent_color: None,
            card_source: None,
            card_animation: None,
        };
        crate::spaces::insert(&pool, &space).await.unwrap();

        space.slug = "wiki".into();
        space.name = "Wiki".into();
        crate::spaces::insert(&pool, &space).await.unwrap();

        assert_eq!(assigned_space_count(&pool, "public").await.unwrap(), 2);
        assert_eq!(assigned_space_count(&pool, "private").await.unwrap(), 0);
    }

    #[tokio::test]
    async fn unassign_spaces_clears_references() {
        let pool = setup().await;
        insert(
            &pool,
            &test_remote("public", "https://example.com/repo.git"),
        )
        .await
        .unwrap();

        let space = crate::spaces::SpaceRow {
            slug: "blog".into(),
            name: "Blog".into(),
            description: None,
            theme: None,
            space_type: "blog".into(),
            layout: None,
            sections_json: None,
            cover: None,
            cover_remix_id: None,
            visibility: SpaceVisibility::Public,
            default_visibility: None,
            default_license: None,
            sort_order: 0,
            backend_name: None,
            git_remote: Some("public".into()),
            cover_video: None,
            card_label: None,
            accent_color: None,
            card_source: None,
            card_animation: None,
        };
        crate::spaces::insert(&pool, &space).await.unwrap();

        let cleared = unassign_spaces(&pool, "public").await.unwrap();
        assert_eq!(cleared, 1);

        let fetched = crate::spaces::get(&pool, "blog").await.unwrap().unwrap();
        assert!(fetched.git_remote.is_none());
    }

    #[tokio::test]
    async fn token_auth_round_trip() {
        let pool = setup().await;
        let mut remote = test_remote("secret", "https://example.com/repo.git");
        remote.auth_method = "token".into();
        remote.username = "deploy-bot".into();
        remote.token = "ghp_xxxxxxxxxxxxxxxxxxxx".into();
        insert(&pool, &remote).await.unwrap();

        let fetched = get(&pool, "secret").await.unwrap().unwrap();
        assert_eq!(fetched.auth_method, "token");
        assert_eq!(fetched.username, "deploy-bot");
        assert_eq!(fetched.token, "ghp_xxxxxxxxxxxxxxxxxxxx");
    }

    // --- Regression tests ---

    /// list_with_counts returns remotes with assigned space counts in one query.
    #[tokio::test]
    async fn list_with_counts_single_query() {
        let pool = setup().await;
        insert(&pool, &test_remote("alpha", "https://example.com/a.git"))
            .await
            .unwrap();
        insert(&pool, &test_remote("beta", "https://example.com/b.git"))
            .await
            .unwrap();

        let space = crate::spaces::SpaceRow {
            slug: "s1".into(),
            name: "S1".into(),
            description: None,
            theme: None,
            space_type: "blog".into(),
            layout: None,
            sections_json: None,
            cover: None,
            cover_remix_id: None,
            visibility: SpaceVisibility::Public,
            default_visibility: None,
            default_license: None,
            sort_order: 0,
            backend_name: None,
            git_remote: Some("alpha".into()),
            cover_video: None,
            card_label: None,
            accent_color: None,
            card_source: None,
            card_animation: None,
        };
        crate::spaces::insert(&pool, &space).await.unwrap();

        let results = list_with_counts(&pool).await.unwrap();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].0.codename, "alpha");
        assert_eq!(results[0].1, 1); // 1 space assigned
        assert_eq!(results[1].0.codename, "beta");
        assert_eq!(results[1].1, 0); // 0 spaces assigned
    }
}

#[cfg(test)]
mod authority_tests;
