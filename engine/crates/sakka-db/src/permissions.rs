use anyhow::Result;
use super::{Pool, q};

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SpacePermission {
    pub user_id:    i64,
    pub space_slug: String,
    pub role:       String,
}

/// Insert or replace a user's role in a specific space.
pub async fn set(
    pool:       &Pool,
    user_id:    i64,
    space_slug: &str,
    role:       &str,
) -> Result<()> {
    sqlx::query(
        &q("INSERT INTO space_permissions (user_id, space_slug, role)
         VALUES ($1, $2, $3)
         ON CONFLICT(user_id, space_slug) DO UPDATE SET role = excluded.role"),
    )
    .bind(user_id)
    .bind(space_slug)
    .bind(role)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn get(
    pool:       &Pool,
    user_id:    i64,
    space_slug: &str,
) -> Result<Option<SpacePermission>> {
    let row = sqlx::query_as::<_, SpacePermission>(
        &q("SELECT * FROM space_permissions WHERE user_id = $1 AND space_slug = $2"),
    )
    .bind(user_id)
    .bind(space_slug)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

pub async fn list_for_user(pool: &Pool, user_id: i64) -> Result<Vec<SpacePermission>> {
    let rows = sqlx::query_as::<_, SpacePermission>(
        &q("SELECT * FROM space_permissions WHERE user_id = $1 ORDER BY space_slug ASC"),
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn list_for_space(
    pool:       &Pool,
    space_slug: &str,
) -> Result<Vec<SpacePermission>> {
    let rows = sqlx::query_as::<_, SpacePermission>(
        &q("SELECT * FROM space_permissions WHERE space_slug = $1 ORDER BY user_id ASC"),
    )
    .bind(space_slug)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn delete(pool: &Pool, user_id: i64, space_slug: &str) -> Result<()> {
    sqlx::query(
        &q("DELETE FROM space_permissions WHERE user_id = $1 AND space_slug = $2"),
    )
    .bind(user_id)
    .bind(space_slug)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn delete_all_for_user(pool: &Pool, user_id: i64) -> Result<()> {
    sqlx::query(&q("DELETE FROM space_permissions WHERE user_id = $1"))
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Pure authorization helper — no DB call, safe to use in sync middleware.
///
/// Rules:
/// - `viewer` → never allowed (read-only role, cannot write anywhere)
/// - `admin` → always allowed (ignores space_permissions entirely)
/// - Non-admin with no permission rows → open access (allowed everywhere)
/// - Non-admin with permission rows → must appear in the list for this space
pub fn can_write_to_space(
    global_role:      &str,
    user_permissions: &[SpacePermission],
    space_slug:       &str,
) -> bool {
    if global_role == "viewer" {
        return false;
    }
    if global_role == "admin" {
        return true;
    }
    if user_permissions.is_empty() {
        return true;
    }
    user_permissions.iter().any(|p| p.space_slug == space_slug)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::init_in_memory;

    async fn make_user(pool: &Pool, username: &str) -> i64 {
        crate::users::create(pool, username, "$2b$hash", crate::users::Role::Author)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn test_set_and_get() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool, "alice").await;
        set(&pool, uid, "tech", "editor").await.unwrap();
        let perm = get(&pool, uid, "tech").await.unwrap().expect("must exist");
        assert_eq!(perm.role, "editor");
    }

    #[tokio::test]
    async fn test_upsert_overwrites_role() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool, "bob").await;
        set(&pool, uid, "tech", "author").await.unwrap();
        set(&pool, uid, "tech", "editor").await.unwrap();
        let perm = get(&pool, uid, "tech").await.unwrap().unwrap();
        assert_eq!(perm.role, "editor");
    }

    #[tokio::test]
    async fn test_get_nonexistent_returns_none() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool, "carol").await;
        assert!(get(&pool, uid, "nonexistent").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_delete_one_leaves_others() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool, "dave").await;
        set(&pool, uid, "tech", "author").await.unwrap();
        set(&pool, uid, "cooking", "author").await.unwrap();

        delete(&pool, uid, "tech").await.unwrap();

        assert!(get(&pool, uid, "tech").await.unwrap().is_none());
        assert!(get(&pool, uid, "cooking").await.unwrap().is_some());
    }

    #[tokio::test]
    async fn test_delete_all_for_user() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool, "eve").await;
        set(&pool, uid, "tech", "author").await.unwrap();
        set(&pool, uid, "cooking", "author").await.unwrap();

        delete_all_for_user(&pool, uid).await.unwrap();

        assert!(list_for_user(&pool, uid).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn test_list_for_user_ordered_by_space_slug() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool, "frank").await;
        set(&pool, uid, "zzz", "author").await.unwrap();
        set(&pool, uid, "aaa", "author").await.unwrap();
        set(&pool, uid, "mmm", "editor").await.unwrap();

        let perms = list_for_user(&pool, uid).await.unwrap();
        assert_eq!(perms.len(), 3);
        assert_eq!(perms[0].space_slug, "aaa");
        assert_eq!(perms[1].space_slug, "mmm");
        assert_eq!(perms[2].space_slug, "zzz");
    }

    #[tokio::test]
    async fn test_list_for_space() {
        let pool = init_in_memory().await.unwrap();
        let u1 = make_user(&pool, "u1").await;
        let u2 = make_user(&pool, "u2").await;
        let u3 = make_user(&pool, "u3").await;
        set(&pool, u1, "tech", "author").await.unwrap();
        set(&pool, u2, "tech", "editor").await.unwrap();
        set(&pool, u3, "cooking", "author").await.unwrap();

        let tech = list_for_space(&pool, "tech").await.unwrap();
        assert_eq!(tech.len(), 2);
        assert!(tech.iter().all(|p| p.space_slug == "tech"));
    }

    // --- can_write_to_space ---

    #[test]
    fn test_admin_always_allowed() {
        let perms: Vec<SpacePermission> = vec![];
        assert!(can_write_to_space("admin", &perms, "any-space"));
    }

    #[test]
    fn test_admin_with_permissions_always_allowed() {
        // Even if somehow the table has rows for an admin, they still pass.
        let perms = vec![SpacePermission {
            user_id: 1, space_slug: "tech".into(), role: "author".into()
        }];
        assert!(can_write_to_space("admin", &perms, "other-space"));
    }

    #[test]
    fn test_no_permissions_open_access() {
        let perms: Vec<SpacePermission> = vec![];
        assert!(can_write_to_space("editor", &perms, "any-space"));
        assert!(can_write_to_space("author", &perms, "any-space"));
    }

    // Regression: fix(engine) RBAC — viewer must never have write access
    #[test]
    fn regression_viewer_must_not_write_to_spaces() {
        let perms: Vec<SpacePermission> = vec![];
        assert!(
            !can_write_to_space("viewer", &perms, "any-space"),
            "viewer must not have write access even with no permission rows"
        );
    }

    // Regression: viewer with explicit space permissions still denied
    #[test]
    fn regression_viewer_denied_even_with_space_entry() {
        let perms = vec![SpacePermission {
            user_id: 1,
            space_slug: "tech".into(),
            role: "viewer".into(),
        }];
        assert!(
            !can_write_to_space("viewer", &perms, "tech"),
            "viewer must not have write access even with a space permission row"
        );
    }

    #[test]
    fn test_with_permissions_restricted_to_listed_spaces() {
        let perms = vec![SpacePermission {
            user_id: 1, space_slug: "tech".into(), role: "author".into()
        }];
        assert!(can_write_to_space("author", &perms, "tech"));
        assert!(!can_write_to_space("author", &perms, "cooking"));
    }

    #[test]
    fn test_with_multiple_permissions() {
        let perms = vec![
            SpacePermission { user_id: 1, space_slug: "tech".into(), role: "author".into() },
            SpacePermission { user_id: 1, space_slug: "cooking".into(), role: "editor".into() },
        ];
        assert!(can_write_to_space("author", &perms, "tech"));
        assert!(can_write_to_space("author", &perms, "cooking"));
        assert!(!can_write_to_space("author", &perms, "music"));
    }

    #[tokio::test]
    async fn test_sql_injection_in_space_slug() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool, "grace").await;
        let injection = "'; DROP TABLE space_permissions; --";
        set(&pool, uid, injection, "author").await.unwrap();
        let perm = get(&pool, uid, injection).await.unwrap().expect("must survive");
        assert_eq!(perm.space_slug, injection);
        assert!(get(&pool, uid, "legit").await.unwrap().is_none());
    }
}
