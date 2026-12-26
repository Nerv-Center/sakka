use super::Pool;
use anyhow::Result;
pub mod visibility;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct AuditRow {
    pub id: i64,
    /// `None` once the account is deleted.
    pub user_id: Option<i64>,
    /// The account's username when the row was written. It stays after the
    /// account is deleted.
    pub username: Option<String>,
    /// The account's id when the row was written. Unlike `user_id` it stays
    /// after the account is deleted; account ids are never reused.
    pub account_id: Option<i64>,
    pub action: String,
    pub resource_type: Option<String>,
    pub resource_id: Option<String>,
    pub detail: Option<String>,
    pub ip_addr: Option<String>,
    pub created_at: i64,
}

/// Well-known action strings. Use these constants to avoid typos in callers.
pub mod actions {
    pub const POST_CREATE: &str = "post.create";
    pub const POST_UPDATE: &str = "post.update";
    pub const POST_DELETE: &str = "post.delete";
    pub const POST_PUBLISH: &str = "post.publish";
    pub const MEDIA_UPLOAD: &str = "media.upload";
    pub const MEDIA_DELETE: &str = "media.delete";
    pub const MEDIA_MOVE: &str = "media.move";
    pub const MEDIA_MIGRATE: &str = "media.migrate";
    pub const USER_LOGIN: &str = "user.login";
    pub const USER_LOGOUT: &str = "user.logout";
    pub const USER_CREATE: &str = "user.create";
    pub const USER_DELETE: &str = "user.delete";
    pub const USER_DISABLE: &str = "user.disable";
    pub const USER_ENABLE: &str = "user.enable";
    pub const SETTINGS_UPDATE: &str = "settings.update";
    pub const STORAGE_DEFAULT: &str = "storage.default";
    pub const STORAGE_SAVE: &str = "storage.save";
    pub const STORAGE_REMOVE: &str = "storage.remove";
    pub const LIB_UPDATE: &str = "lib.update";
    pub const LIB_DELETE: &str = "lib.delete";
    pub const USER_LOGIN_FAIL: &str = "user.login_fail";
    pub const PASSKEY_ADD: &str = "passkey.add";
    pub const PASSKEY_DELETE: &str = "passkey.delete";
    pub const TOTP_REMOVE: &str = "user.totp.remove";
    pub const SPACE_CREATE: &str = "space.create";
    pub const SPACE_UPDATE: &str = "space.update";
    pub const CATEGORY_CREATE: &str = "category.create";
    pub const CATEGORY_UPDATE: &str = "category.update";
    pub const CATEGORY_DELETE: &str = "category.delete";
    pub const CATEGORY_DELETE_KEPT: &str = "category.delete_kept";
    pub const THEME_CREATE: &str = "theme.create";
    pub const THEME_DELETE: &str = "theme.delete";
    pub const THEME_UPDATE: &str = "theme.update";
    pub const THEME_IMPORT: &str = "theme.import";
    pub const THEME_EXPORT: &str = "theme.export";
    pub const GIT_SYNC: &str = "git.sync";
    pub const GIT_CONFIG: &str = "git.config";
    pub const ROLE_CHANGE: &str = "user.role_change";
    pub const UPLOAD_ALLOWANCE_CHANGE: &str = "user.upload_allowance_change";
    pub const PASSWORD_CHANGE: &str = "user.password_change";
    pub const PASSWORD_RESET_ADMIN: &str = "user.password_reset_by_admin";
    pub const INVITE_CREATE: &str = "invite.create";
    pub const INVITE_REDEEM: &str = "invite.redeem";
    pub const SPACE_CEILING_UPDATE: &str = "space.role_ceiling_update";
    pub const SPACE_CUSTOMIZATION_POLICY_UPDATE: &str = "space.customization_policy_update";
}

/// Record an audit row in a write transaction of its own, for a change that
/// is not a database write (a file, a git push, a refused sign-in) and so has
/// no transaction to share.
///
/// It waits its turn in the per-process write queue ([`crate::begin_write`]),
/// so it must not be called while the same task holds a `begin_write`
/// transaction or a writer that owns one (`Authorized`, `AdminWrite`,
/// `GitRemoteWrite`, `SpaceWrite`, a media claim transaction): on SQLite it
/// would wait on itself. A database write records its row inside its own
/// transaction with [`log_in`] instead.
pub async fn log(
    pool: &Pool,
    user_id: Option<i64>,
    action: &str,
    resource_type: Option<&str>,
    resource_id: Option<&str>,
    detail: Option<&str>,
    ip_addr: Option<&str>,
) -> Result<()> {
    // log_in reads before it inserts; a deferred SQLite transaction whose
    // read predates another writer's commit fails its insert at once.
    let mut tx = crate::begin_write(pool).await?;
    log_in(
        &mut tx,
        user_id,
        action,
        resource_type,
        resource_id,
        detail,
        ip_addr,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// An audit row that a sakka-db write records in its own transaction, by
/// the actor that write checked.
#[derive(Debug, Clone, Copy)]
pub struct Entry<'a> {
    pub action: &'a str,
    pub resource_type: Option<&'a str>,
    pub resource_id: Option<&'a str>,
    pub detail: Option<&'a str>,
}

impl Entry<'_> {
    /// Record this row inside `tx` for `user_id`.
    pub async fn log_in(
        &self,
        tx: &mut sqlx::Transaction<'_, crate::Db>,
        user_id: Option<i64>,
    ) -> Result<()> {
        log_in(
            tx,
            user_id,
            self.action,
            self.resource_type,
            self.resource_id,
            self.detail,
            None,
        )
        .await
    }
}

/// An audit row about a post that a post write records in its own
/// transaction. The write names the post: `resource_type` is `post` and
/// `resource_id` is the post's `space/category/slug` after the write, so a
/// write that moves the post names where it lives now.
#[derive(Debug, Clone, Copy)]
pub struct PostEntry<'a> {
    pub action: &'a str,
    pub detail: Option<&'a str>,
}

impl PostEntry<'_> {
    /// Record this row inside `tx` for `user_id`, on the post at
    /// `space/category/slug`.
    pub async fn log_in(
        &self,
        tx: &mut sqlx::Transaction<'_, crate::Db>,
        user_id: Option<i64>,
        space: &str,
        category: &str,
        slug: &str,
    ) -> Result<()> {
        let address = format!("{space}/{category}/{slug}");
        log_in(
            tx,
            user_id,
            self.action,
            Some("post"),
            Some(&address),
            self.detail,
            None,
        )
        .await
    }
}

/// Lock `user_id`'s account row until `tx` ends and return the id an audit
/// row written in `tx` names: `None` when the account is already deleted,
/// which is the value the row's `ON DELETE SET NULL` key would have taken.
///
/// A write authorized before its transaction (a media claim) can commit after
/// its account was deleted, and its row must not name the missing account.
/// Call this before the transaction touches any row the account delete's
/// cascade updates: the delete locks the account row first, so on PostgreSQL
/// taking it later, at the audit insert's key check, deadlocks with it.
///
/// It takes a [`crate::WriteTransaction`]: on SQLite the lock is the
/// transaction's own `BEGIN IMMEDIATE` write lock, and the read is plain.
pub(crate) async fn lock_actor(
    tx: &mut crate::WriteTransaction,
    user_id: Option<i64>,
) -> Result<Option<i64>> {
    let Some(user_id) = user_id else {
        return Ok(None);
    };
    #[cfg(feature = "postgres")]
    let sql = "SELECT id FROM users WHERE id = $1 FOR KEY SHARE";
    #[cfg(feature = "sqlite")]
    let sql = "SELECT id FROM users WHERE id = $1";
    Ok(sqlx::query_scalar(crate::sq(sql))
        .bind(user_id)
        .fetch_optional(&mut ***tx)
        .await?)
}

/// Record an audit row inside the caller's transaction, so it commits with
/// the write it describes or not at all.
pub async fn log_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    user_id: Option<i64>,
    action: &str,
    resource_type: Option<&str>,
    resource_id: Option<&str>,
    detail: Option<&str>,
    ip_addr: Option<&str>,
) -> Result<()> {
    let now = sakka_content::dates::now_seconds();
    let scope = visibility::scope_key(tx, action, resource_type, resource_id, detail).await?;
    let post = visibility::post_address(resource_type, resource_id);
    sqlx::query(crate::sq(
        "INSERT INTO audit_log
         (user_id, action, resource_type, resource_id, detail, ip_addr, created_at, scope_key,
          post_space, post_category, post_slug, username, account_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11,
                 (SELECT username FROM users WHERE id = $12), $13)",
    ))
    .bind(user_id)
    .bind(action)
    .bind(resource_type)
    .bind(resource_id)
    .bind(detail)
    .bind(ip_addr)
    .bind(now)
    .bind(scope)
    .bind(post.map(|(space, _, _)| space))
    .bind(post.map(|(_, category, _)| category))
    .bind(post.map(|(_, _, slug)| slug))
    .bind(user_id)
    .bind(user_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// List all events, newest first. Use `limit`/`offset` for pagination.
pub async fn list(pool: &Pool, limit: i64, offset: i64) -> Result<Vec<AuditRow>> {
    let rows = sqlx::query_as::<_, AuditRow>(crate::sq(
        "SELECT a.* FROM audit_log a ORDER BY a.created_at DESC, a.id DESC LIMIT $1 OFFSET $2",
    ))
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn list_for_user(
    pool: &Pool,
    user_id: i64,
    limit: i64,
    offset: i64,
) -> Result<Vec<AuditRow>> {
    let rows = sqlx::query_as::<_, AuditRow>(crate::sq(
        "SELECT a.* FROM audit_log a
         WHERE a.user_id = $1
         ORDER BY a.created_at DESC, a.id DESC
         LIMIT $2 OFFSET $3",
    ))
    .bind(user_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn list_for_resource(
    pool: &Pool,
    resource_type: &str,
    resource_id: &str,
) -> Result<Vec<AuditRow>> {
    let rows = sqlx::query_as::<_, AuditRow>(crate::sq(
        "SELECT a.* FROM audit_log a
         WHERE a.resource_type = $1 AND a.resource_id = $2
         ORDER BY a.created_at DESC, a.id DESC",
    ))
    .bind(resource_type)
    .bind(resource_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Delete audit log entries older than `retention_days` days.
/// Returns the number of rows deleted.
pub async fn delete_older_than(pool: &Pool, retention_days: i64) -> Result<u64> {
    let cutoff = sakka_content::dates::now_seconds() - (retention_days * 86400);
    let result = sqlx::query(crate::sq("DELETE FROM audit_log WHERE created_at < $1"))
        .bind(cutoff)
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::pool as test_database;

    #[tokio::test]
    async fn test_audit_identity_all_read_paths_and_deleted_users() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;
        log(
            &pool,
            Some(uid),
            actions::POST_CREATE,
            Some("post"),
            Some("hello"),
            None,
            None,
        )
        .await
        .unwrap();
        log(
            &pool,
            None,
            actions::USER_LOGIN_FAIL,
            None,
            None,
            None,
            Some("203.0.113.5"),
        )
        .await
        .unwrap();

        let all = list(&pool, 10, 0).await.unwrap();
        assert_eq!(all.len(), 2);
        assert!(all[0].username.is_none());
        assert!(all[0].account_id.is_none());
        assert_eq!(all[1].username.as_deref(), Some("alice"));
        assert_eq!(all[1].account_id, Some(uid));
        let user = list_for_user(&pool, uid, 10, 0).await.unwrap();
        assert_eq!(user.len(), 1);
        assert_eq!(user[0].username.as_deref(), Some("alice"));
        let resource = list_for_resource(&pool, "post", "hello").await.unwrap();
        assert_eq!(resource.len(), 1);
        assert_eq!(resource[0].username.as_deref(), Some("alice"));

        // Deleting an account keeps its audit events and the name and id of
        // the account that wrote them.
        crate::users::delete(&pool, uid).await.unwrap();
        let all = list(&pool, 10, 0).await.unwrap();
        assert_eq!(all.len(), 2);
        assert!(all[1].user_id.is_none());
        assert_eq!(all[1].username.as_deref(), Some("alice"));
        assert_eq!(all[1].account_id, Some(uid));
        assert_eq!(
            list_for_resource(&pool, "post", "hello")
                .await
                .unwrap()
                .len(),
            1
        );
    }

    async fn make_user(pool: &Pool, username: &str) -> i64 {
        crate::users::create(pool, username, "$2b$hash", crate::users::Role::User)
            .await
            .unwrap()
    }

    /// Rows written before the username and account id columns get their
    /// account's name and id; rows of accounts already deleted, and rows with
    /// no account, get neither.
    #[tokio::test]
    async fn upgrade_records_the_username_of_existing_rows() {
        let pool = crate::test_support::pool_at_version(132).await;
        let kept = make_user(&pool, "kept").await;
        let gone = make_user(&pool, "gone").await;
        for user in [Some(kept), Some(gone), None] {
            sqlx::query(crate::sq(
                "INSERT INTO audit_log (user_id,action,created_at) VALUES ($1,'post.update',1)",
            ))
            .bind(user)
            .execute(&pool)
            .await
            .unwrap();
        }
        // What deleting the account leaves of its row.
        sqlx::query(crate::sq(
            "UPDATE audit_log SET user_id = NULL WHERE user_id = $1",
        ))
        .bind(gone)
        .execute(&pool)
        .await
        .unwrap();

        crate::test_support::finish_migrations(&pool).await;

        let rows: Vec<(Option<String>, Option<i64>)> =
            sqlx::query_as("SELECT username, account_id FROM audit_log ORDER BY id")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(
            rows,
            [
                (Some("kept".to_owned()), Some(kept)),
                (None, None),
                (None, None)
            ]
        );
    }

    #[tokio::test]
    async fn upgrade_fills_post_address_from_resource_id() {
        let pool = crate::test_support::pool_at_version(122).await;
        for (kind, id) in [
            ("post", "vault/general/canary"),
            ("post", "hello"),
            ("post", "vault/general/canary/extra"),
            ("media", "vault/general/canary"),
        ] {
            sqlx::query(crate::sq(
                "INSERT INTO audit_log (action,resource_type,resource_id,created_at)
                 VALUES ('post.update',$1,$2,1)",
            ))
            .bind(kind)
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
        }

        crate::test_support::finish_migrations(&pool).await;

        type Address = (Option<String>, Option<String>, Option<String>);
        let rows: Vec<(String, Option<String>, Option<String>, Option<String>)> =
            sqlx::query_as(crate::sq(
                "SELECT resource_id,post_space,post_category,post_slug FROM audit_log ORDER BY id",
            ))
            .fetch_all(&pool)
            .await
            .unwrap();
        let address = |row: &(String, Option<String>, Option<String>, Option<String>)| -> Address {
            (row.1.clone(), row.2.clone(), row.3.clone())
        };
        assert_eq!(
            address(&rows[0]),
            (
                Some("vault".into()),
                Some("general".into()),
                Some("canary".into())
            )
        );
        for row in &rows[1..] {
            assert_eq!(address(row), (None, None, None), "{}", row.0);
        }
    }

    #[test]
    fn post_address_needs_a_post_with_three_parts() {
        assert_eq!(
            visibility::post_address(Some("post"), Some("vault/general/canary")),
            Some(("vault", "general", "canary"))
        );
        assert_eq!(visibility::post_address(Some("post"), Some("hello")), None);
        assert_eq!(
            visibility::post_address(Some("post"), Some("a/b/c/d")),
            None
        );
        assert_eq!(visibility::post_address(Some("media"), Some("a/b/c")), None);
        assert_eq!(visibility::post_address(Some("post"), None), None);
    }

    #[tokio::test]
    async fn upgrade_restores_only_aggregate_crawler_audit_visibility() {
        let pool = crate::test_support::pool_at_version(99).await;
        let uid = make_user(&pool, "crawler-auditor").await;
        for (action, kind, id, detail) in [
            (
                "crawler.observation",
                "crawler",
                None,
                r#"{"reason":"requests","counts":{"requests":3}}"#,
            ),
            (
                "crawler.unknown",
                "crawler",
                None,
                r#"{"document":"vault/general/private-canary"}"#,
            ),
            (
                "crawler.observation",
                "crawler",
                Some("vault/general/private-canary"),
                r#"{"reason":"requests"}"#,
            ),
            (
                "post.update",
                "post",
                Some("vault/general/private-canary"),
                "{}",
            ),
        ] {
            sqlx::query(crate::sq(
                "INSERT INTO audit_log (action,resource_type,resource_id,detail,created_at)
                 VALUES ($1,$2,$3,$4,1)",
            ))
            .bind(action)
            .bind(kind)
            .bind(id)
            .bind(detail)
            .execute(&pool)
            .await
            .unwrap();
        }
        // Rows written before the ownership snapshot carry no visible scope.
        let scopes: Vec<String> = sqlx::query_scalar("SELECT DISTINCT scope_key FROM audit_log")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(scopes, ["*"]);

        crate::test_support::finish_migrations(&pool).await;

        let visible = visibility::list(&pool, uid, None, None, 10, 0)
            .await
            .unwrap();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].action, "crawler.observation");
        assert!(visible[0].resource_id.is_none());
        assert!(
            !visible[0]
                .detail
                .as_ref()
                .unwrap()
                .contains("private-canary")
        );
    }

    #[tokio::test]
    async fn test_log_and_list() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;
        log(
            &pool,
            Some(uid),
            actions::POST_CREATE,
            Some("post"),
            Some("tech/linux/wayland"),
            None,
            Some("127.0.0.1"),
        )
        .await
        .unwrap();

        let entries = list(&pool, 10, 0).await.unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].user_id, Some(uid));
        assert_eq!(entries[0].action, actions::POST_CREATE);
        assert_eq!(entries[0].resource_type.as_deref(), Some("post"));
        assert_eq!(
            entries[0].resource_id.as_deref(),
            Some("tech/linux/wayland")
        );
        assert_eq!(entries[0].ip_addr.as_deref(), Some("127.0.0.1"));
    }

    #[tokio::test]
    async fn test_multiple_entries_ordered_desc() {
        let pool = test_database().await;
        let uid = make_user(&pool, "bob").await;
        log(
            &pool,
            Some(uid),
            actions::POST_CREATE,
            None,
            None,
            None,
            None,
        )
        .await
        .unwrap();
        log(
            &pool,
            Some(uid),
            actions::POST_UPDATE,
            None,
            None,
            None,
            None,
        )
        .await
        .unwrap();
        log(
            &pool,
            Some(uid),
            actions::POST_DELETE,
            None,
            None,
            None,
            None,
        )
        .await
        .unwrap();

        let entries = list(&pool, 10, 0).await.unwrap();
        assert_eq!(entries.len(), 3);
        // Newest first
        assert_eq!(entries[0].action, actions::POST_DELETE);
        assert_eq!(entries[2].action, actions::POST_CREATE);
    }

    #[tokio::test]
    async fn test_list_pagination() {
        let pool = test_database().await;
        let uid = make_user(&pool, "carol").await;
        for i in 0..5 {
            log(
                &pool,
                Some(uid),
                actions::MEDIA_UPLOAD,
                Some("media"),
                Some(&i.to_string()),
                None,
                None,
            )
            .await
            .unwrap();
        }

        let page1 = list(&pool, 2, 0).await.unwrap();
        let page2 = list(&pool, 2, 2).await.unwrap();
        assert_eq!(page1.len(), 2);
        assert_eq!(page2.len(), 2);
        assert_ne!(page1[0].id, page2[0].id);
    }

    #[tokio::test]
    async fn test_list_for_user_filters_correctly() {
        let pool = test_database().await;
        let u1 = make_user(&pool, "u1").await;
        let u2 = make_user(&pool, "u2").await;
        log(&pool, Some(u1), actions::USER_LOGIN, None, None, None, None)
            .await
            .unwrap();
        log(
            &pool,
            Some(u1),
            actions::POST_CREATE,
            None,
            None,
            None,
            None,
        )
        .await
        .unwrap();
        log(&pool, Some(u2), actions::USER_LOGIN, None, None, None, None)
            .await
            .unwrap();

        let u1_log = list_for_user(&pool, u1, 10, 0).await.unwrap();
        assert_eq!(u1_log.len(), 2);
        assert!(u1_log.iter().all(|e| e.user_id == Some(u1)));
    }

    #[tokio::test]
    async fn test_list_for_resource_filters_correctly() {
        let pool = test_database().await;
        let uid = make_user(&pool, "dave").await;
        log(
            &pool,
            Some(uid),
            actions::POST_UPDATE,
            Some("post"),
            Some("slug-a"),
            None,
            None,
        )
        .await
        .unwrap();
        log(
            &pool,
            Some(uid),
            actions::POST_DELETE,
            Some("post"),
            Some("slug-a"),
            None,
            None,
        )
        .await
        .unwrap();
        log(
            &pool,
            Some(uid),
            actions::POST_CREATE,
            Some("post"),
            Some("slug-b"),
            None,
            None,
        )
        .await
        .unwrap();

        let slug_a = list_for_resource(&pool, "post", "slug-a").await.unwrap();
        assert_eq!(slug_a.len(), 2);
        assert!(
            slug_a
                .iter()
                .all(|e| e.resource_id.as_deref() == Some("slug-a"))
        );
    }

    #[tokio::test]
    async fn test_null_user_id_for_system_action() {
        let pool = test_database().await;
        log(
            &pool,
            None,
            actions::POST_PUBLISH,
            Some("post"),
            Some("slug"),
            None,
            None,
        )
        .await
        .unwrap();

        let entries = list(&pool, 10, 0).await.unwrap();
        assert_eq!(entries.len(), 1);
        assert!(entries[0].user_id.is_none());
    }

    #[tokio::test]
    async fn test_detail_json_round_trip() {
        let pool = test_database().await;
        let uid = make_user(&pool, "eve").await;
        let detail = r#"{"old_title":"foo","new_title":"bar"}"#;
        log(
            &pool,
            Some(uid),
            actions::POST_UPDATE,
            Some("post"),
            Some("slug"),
            Some(detail),
            None,
        )
        .await
        .unwrap();

        let entry = list(&pool, 1, 0).await.unwrap().into_iter().next().unwrap();
        assert_eq!(entry.detail.as_deref(), Some(detail));
    }

    #[tokio::test]
    async fn test_sql_injection_in_action() {
        let pool = test_database().await;
        let injection = "'; DROP TABLE audit_log; --";
        log(&pool, None, injection, None, None, None, None)
            .await
            .unwrap();
        // Table must survive.
        let entries = list(&pool, 10, 0).await.unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].action, injection);
    }

    #[tokio::test]
    async fn test_sql_injection_in_resource_id() {
        let pool = test_database().await;
        let injection = "'; DELETE FROM audit_log; --";
        log(
            &pool,
            None,
            actions::POST_DELETE,
            Some("post"),
            Some(injection),
            None,
            None,
        )
        .await
        .unwrap();
        let entries = list(&pool, 10, 0).await.unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].resource_id.as_deref(), Some(injection));
    }

    #[tokio::test]
    async fn test_sql_injection_in_ip_addr() {
        let pool = test_database().await;
        let injection = "1.2.3.4'; DROP TABLE audit_log; --";
        log(
            &pool,
            None,
            actions::USER_LOGIN,
            None,
            None,
            None,
            Some(injection),
        )
        .await
        .unwrap();
        let entries = list(&pool, 10, 0).await.unwrap();
        assert_eq!(entries[0].ip_addr.as_deref(), Some(injection));
    }

    /// Regression: audit_log previously grew unboundedly.
    /// delete_older_than provides retention cleanup.
    #[tokio::test]
    async fn test_delete_older_than_removes_old_entries() {
        let pool = test_database().await;
        let uid = make_user(&pool, "retention_test").await;

        // Insert entries with artificially old timestamps (91 days ago)
        let old_ts = sakka_content::dates::now_seconds() - (91 * 86400);
        sqlx::query(crate::sq(
            "INSERT INTO audit_log (user_id, action, created_at) VALUES ($1, $2, $3)",
        ))
        .bind(uid)
        .bind(actions::POST_CREATE)
        .bind(old_ts)
        .execute(&pool)
        .await
        .unwrap();

        // 90-day retention should delete entries older than 90 days
        let deleted = delete_older_than(&pool, 90).await.unwrap();
        assert_eq!(deleted, 1, "should delete entries older than 90 days");
        assert!(list(&pool, 10, 0).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn test_delete_older_than_keeps_recent() {
        let pool = test_database().await;
        let uid = make_user(&pool, "keep_test").await;

        log(
            &pool,
            Some(uid),
            actions::POST_CREATE,
            None,
            None,
            None,
            None,
        )
        .await
        .unwrap();

        // 365-day retention should keep entries just created
        let deleted = delete_older_than(&pool, 365).await.unwrap();
        assert_eq!(deleted, 0, "should keep recent entries");
        assert_eq!(list(&pool, 10, 0).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn test_invite_action_constants_logged() {
        let pool = test_database().await;
        let uid = make_user(&pool, "inviter").await;
        log(
            &pool,
            Some(uid),
            actions::INVITE_CREATE,
            Some("invitation"),
            Some("tokhash"),
            Some("{\"space\":\"tech\",\"role\":\"author\"}"),
            Some("127.0.0.1"),
        )
        .await
        .unwrap();
        log(
            &pool,
            Some(uid),
            actions::INVITE_REDEEM,
            Some("invitation"),
            Some("tokhash"),
            None,
            None,
        )
        .await
        .unwrap();

        let entries = list(&pool, 10, 0).await.unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].action, actions::INVITE_REDEEM);
        assert_eq!(entries[1].action, actions::INVITE_CREATE);
        assert_eq!(entries[1].resource_type.as_deref(), Some("invitation"));
    }

    /// `log` reads the space's content reference before it inserts. Writers
    /// committing in between must make it wait, never fail it.
    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn log_waits_for_concurrent_writers() {
        const ROUNDS: usize = 200;
        const TASKS: usize = 4;
        let project = tempfile::TempDir::new().unwrap();
        let pool = crate::test_support::concurrent_pool(project.path()).await;
        let mut tasks = tokio::task::JoinSet::new();
        for task in 0..TASKS {
            let writer = pool.clone();
            tasks.spawn(async move {
                for round in 0..ROUNDS {
                    let mut tx = crate::begin_write(&writer).await?;
                    sqlx::query(crate::sq(
                        "INSERT INTO settings (key, value, updated_at) VALUES ($1, $2, $3)",
                    ))
                    .bind(format!("busy-writer-{task}-{round}"))
                    .bind("1")
                    .bind(0_i64)
                    .execute(&mut **tx)
                    .await?;
                    tx.commit().await?;
                }
                anyhow::Ok(None)
            });
            let logger = pool.clone();
            tasks.spawn(async move {
                for round in 0..ROUNDS {
                    if let Err(error) = log(
                        &logger,
                        None,
                        actions::SPACE_UPDATE,
                        Some("space"),
                        Some("docs"),
                        None,
                        None,
                    )
                    .await
                    {
                        return Ok(Some(format!("round {round}: {error:#}")));
                    }
                }
                Ok(None)
            });
        }
        let mut failures = Vec::new();
        while let Some(done) = tasks.join_next().await {
            if let Some(failure) = done.unwrap().unwrap() {
                failures.push(failure);
            }
        }
        assert!(failures.is_empty(), "audit::log failed: {failures:#?}");
    }
}
