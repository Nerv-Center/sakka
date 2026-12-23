use super::Pool;
use anyhow::Result;

/// Private spaces with no enabled administrator, which need local ownership
/// repair; never grants permissions.
pub async fn private_spaces_without_admins(pool: &Pool) -> Result<Vec<String>> {
    Ok(sqlx::query_scalar(crate::sq(
        "SELECT s.slug FROM spaces s WHERE s.visibility NOT IN ('public','unlisted')
         AND NOT EXISTS (SELECT 1 FROM space_permissions p JOIN users u ON u.id=p.user_id
                         WHERE p.space_slug=s.slug AND p.role IN ('space-admin','admin')
                           AND u.disabled = FALSE)
         ORDER BY s.slug",
    ))
    .fetch_all(pool)
    .await?)
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SpacePermission {
    pub user_id: i64,
    pub space_slug: String,
    pub role: String,
}

/// Insert or replace a user's role in a specific space. A role that may not
/// write blocks the user's scheduled posts there.
pub async fn set(pool: &Pool, user_id: i64, space_slug: &str, role: &str) -> Result<()> {
    let mut tx = crate::begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    crate::grant_authority::lock_space(&mut tx, space_slug).await?;
    set_in(&mut tx, user_id, space_slug, role).await?;
    tx.commit().await?;
    Ok(())
}

pub(crate) async fn set_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    user_id: i64,
    space_slug: &str,
    role: &str,
) -> Result<()> {
    sqlx::query(crate::sq(
        "INSERT INTO space_permissions (user_id, space_slug, role)
         VALUES ($1, $2, $3)
         ON CONFLICT(user_id, space_slug) DO UPDATE SET role = excluded.role",
    ))
    .bind(user_id)
    .bind(space_slug)
    .bind(role)
    .execute(&mut **tx)
    .await?;
    if !is_write_role(role) {
        crate::post_schedules::block_scheduled_in(tx, user_id, Some(space_slug)).await?;
    }
    Ok(())
}

/// Commit a permission grant only while the request's actor still has space
/// administration authority and an active personal credential.
pub async fn set_authorized(
    pool: &Pool,
    actor: crate::grant_authority::GrantActor<'_>,
    user_id: i64,
    space_slug: &str,
    role: &str,
) -> Result<bool> {
    let mut tx = crate::begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    if crate::grant_authority::current(&mut tx, actor, Some(space_slug)).await?
        != crate::grant_authority::GrantStatus::Current
    {
        return Ok(false);
    }
    set_in(&mut tx, user_id, space_slug, role).await?;
    tx.commit().await?;
    Ok(true)
}

pub async fn get(pool: &Pool, user_id: i64, space_slug: &str) -> Result<Option<SpacePermission>> {
    let row = sqlx::query_as::<_, SpacePermission>(crate::sq(
        "SELECT * FROM space_permissions WHERE user_id = $1 AND space_slug = $2",
    ))
    .bind(user_id)
    .bind(space_slug)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

pub async fn list_for_user(pool: &Pool, user_id: i64) -> Result<Vec<SpacePermission>> {
    let rows = sqlx::query_as::<_, SpacePermission>(crate::sq(
        "SELECT * FROM space_permissions WHERE user_id = $1 ORDER BY space_slug ASC",
    ))
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn list_for_space(pool: &Pool, space_slug: &str) -> Result<Vec<SpacePermission>> {
    let rows = sqlx::query_as::<_, SpacePermission>(crate::sq(
        "SELECT * FROM space_permissions WHERE space_slug = $1 ORDER BY user_id ASC",
    ))
    .bind(space_slug)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// A space member with their username resolved — for suggesting share
/// recipients. Distinct from `SpacePermission` (raw rows, no usernames).
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SpaceMember {
    pub user_id: i64,
    pub username: String,
    pub role: String,
}

/// List the members of a space (everyone with an explicit per-space role),
/// usernames resolved in a single indexed join. Powers the draft-sharing
/// recipient suggestions, scoped to one space — never the global user roster.
pub async fn list_members(pool: &Pool, space_slug: &str) -> Result<Vec<SpaceMember>> {
    let rows = sqlx::query_as::<_, SpaceMember>(crate::sq(
        "SELECT sp.user_id AS user_id, u.username AS username, sp.role AS role \
            FROM space_permissions sp JOIN users u ON u.id = sp.user_id \
            WHERE sp.space_slug = $1 ORDER BY u.username ASC",
    ))
    .bind(space_slug)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Remove a user's role in a space, which blocks their scheduled posts there.
pub async fn delete(pool: &Pool, user_id: i64, space_slug: &str) -> Result<()> {
    let mut tx = crate::begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    crate::grant_authority::lock_space(&mut tx, space_slug).await?;
    delete_in(&mut tx, user_id, space_slug).await?;
    tx.commit().await?;
    Ok(())
}

async fn delete_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    user_id: i64,
    space_slug: &str,
) -> Result<()> {
    sqlx::query(crate::sq(
        "DELETE FROM space_permissions WHERE user_id = $1 AND space_slug = $2",
    ))
    .bind(user_id)
    .bind(space_slug)
    .execute(&mut **tx)
    .await?;
    crate::post_schedules::block_scheduled_in(tx, user_id, Some(space_slug)).await?;
    Ok(())
}

/// Remove a permission only while the request's actor still has current
/// administration authority for that space.
pub async fn delete_authorized(
    pool: &Pool,
    actor: crate::grant_authority::GrantActor<'_>,
    user_id: i64,
    space_slug: &str,
) -> Result<bool> {
    let mut tx = crate::begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    if crate::grant_authority::current(&mut tx, actor, Some(space_slug)).await?
        != crate::grant_authority::GrantStatus::Current
    {
        return Ok(false);
    }
    delete_in(&mut tx, user_id, space_slug).await?;
    tx.commit().await?;
    Ok(true)
}

/// Remove a user's role in every space, which blocks their scheduled posts.
pub async fn delete_all_for_user(pool: &Pool, user_id: i64) -> Result<()> {
    let mut tx = crate::begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    sqlx::query(crate::sq(
        "DELETE FROM space_permissions WHERE user_id = $1",
    ))
    .bind(user_id)
    .execute(&mut **tx)
    .await?;
    crate::post_schedules::block_scheduled_in(&mut tx, user_id, None).await?;
    tx.commit().await?;
    Ok(())
}

/// The per-space write threshold: `author` or above. Centralized so the
/// per-space and any-space checks can never drift apart (reader is read-only).
pub fn is_write_role(role: &str) -> bool {
    matches!(role, "author" | "editor" | "space-admin")
}

/// Pure authorization helper — no DB call, safe to use in sync middleware.
///
/// Rules (per the locked RBAC model, 2-tier system roles):
/// - `admin` → allowed if they have an explicit space-admin per-space role.
///   System admin does NOT auto-grant write access; they must be invited to
///   the space. If they have zero rows they are denied like any other user.
/// - `user` (or any non-admin role) → must have an explicit space-level row
///   with role `author`, `editor`, or `space-admin` in the target space.
///   Readers cannot write.
///
/// The old "no permission rows → open access" shortcut has been removed.
/// Every newly-created space must have at least one space-admin row (the
/// creator, auto-granted in the API handler). Existing spaces are backfilled
/// by migration 0050 (PG) / 0015 (SQLite).
///
/// Per-space write threshold: `author` or above (reader cannot write).
pub fn can_write_to_space(
    _global_role: &str,
    user_permissions: &[SpacePermission],
    space_slug: &str,
) -> bool {
    user_permissions
        .iter()
        .any(|p| p.space_slug == space_slug && is_write_role(&p.role))
}

/// Returns true iff the user has any per-space role (reader, author, editor,
/// space-admin) in the given space.  Used by RBAC checks where read-level
/// access is sufficient (e.g. reading private media in a private space).
pub async fn has_any_role_in_space(pool: &Pool, user_id: i64, space_slug: &str) -> Result<bool> {
    Ok(get(pool, user_id, space_slug).await?.is_some())
}

/// Returns true iff the user has author/editor/space-admin role in the
/// given space.  Used by RBAC checks where write-level access is required
/// (e.g. changing media visibility, reading private media in a public space).
pub async fn has_write_role_in_space(pool: &Pool, user_id: i64, space_slug: &str) -> Result<bool> {
    match get(pool, user_id, space_slug).await? {
        Some(perm) => Ok(is_write_role(&perm.role)),
        None => Ok(false),
    }
}

/// Returns true iff the user holds a write-level role (author/editor/space-admin)
/// in AT LEAST ONE space. Gates space-agnostic authoring tools — e.g. the Typst
/// preview compiler, which takes a raw body with no single space to check — so a
/// pure reader (or a user invited to nothing) is denied. Distinct from
/// `has_write_role_in_space`, which checks one named space.
pub async fn has_any_write_role(pool: &Pool, user_id: i64) -> Result<bool> {
    Ok(list_for_user(pool, user_id)
        .await?
        .iter()
        .any(|p| is_write_role(&p.role)))
}

/// Returns true iff the user holds the `space-admin` role in the given space —
/// the top per-space role, which alone may administer that space's membership
/// (invite/set/remove roles) and categories. Editors and below cannot.
pub async fn has_space_admin_role(pool: &Pool, user_id: i64, space_slug: &str) -> Result<bool> {
    match get(pool, user_id, space_slug).await? {
        Some(perm) => Ok(perm.role == "space-admin"),
        None => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::pool as test_database;

    async fn make_user(pool: &Pool, username: &str) -> i64 {
        crate::users::create(pool, username, "$2b$hash", crate::users::Role::User)
            .await
            .unwrap()
    }

    async fn make_space(pool: &Pool, slug: &str) {
        sqlx::query(crate::sq("INSERT INTO spaces (slug, name) VALUES ($1, $2)"))
            .bind(slug)
            .bind(slug)
            .execute(pool)
            .await
            .unwrap();
    }

    async fn personal_hash(pool: &Pool, user_id: i64, raw: &str) -> String {
        let hash = sakka_auth::sha256_hex(raw);
        crate::api_tokens::create(pool, user_id, raw, &hash, "user", None)
            .await
            .unwrap();
        hash
    }

    #[tokio::test]
    async fn removed_space_admin_cannot_commit_a_held_permission_grant() {
        use crate::grant_authority::GrantActor;
        let pool = test_database().await;
        make_space(&pool, "proof").await;
        let actor_id = make_user(&pool, "former-space-admin").await;
        let target_id = make_user(&pool, "ctf-held-space-grant").await;
        set(&pool, actor_id, "proof", "space-admin").await.unwrap();
        let hash = personal_hash(&pool, actor_id, "synthetic-held-grant").await;
        delete(&pool, actor_id, "proof").await.unwrap();

        let allowed = set_authorized(
            &pool,
            GrantActor::Personal {
                user_id: actor_id,
                presenting_hash: &hash,
            },
            target_id,
            "proof",
            "editor",
        )
        .await
        .unwrap();
        assert!(!allowed);
        assert!(get(&pool, target_id, "proof").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn reader_and_editor_cannot_commit_permission_grants() {
        use crate::grant_authority::GrantActor;
        let pool = test_database().await;
        make_space(&pool, "proof").await;
        let actor_id = make_user(&pool, "limited-member").await;
        let target_id = make_user(&pool, "grant-target").await;
        let hash = personal_hash(&pool, actor_id, "synthetic-limited-member").await;
        for role in ["reader", "editor"] {
            set(&pool, actor_id, "proof", role).await.unwrap();
            assert!(
                !set_authorized(
                    &pool,
                    GrantActor::Personal {
                        user_id: actor_id,
                        presenting_hash: &hash
                    },
                    target_id,
                    "proof",
                    "author",
                )
                .await
                .unwrap()
            );
            assert!(get(&pool, target_id, "proof").await.unwrap().is_none());
        }
    }

    #[tokio::test]
    async fn current_space_and_system_admins_can_commit_permission_grants() {
        use crate::grant_authority::GrantActor;
        let pool = test_database().await;
        make_space(&pool, "proof").await;
        let space_admin = make_user(&pool, "current-space-admin").await;
        let system_admin = crate::users::create(
            &pool,
            "current-system-admin",
            "$2b$hash",
            crate::users::Role::Admin,
        )
        .await
        .unwrap();
        let target_id = make_user(&pool, "current-grant-target").await;
        set(&pool, space_admin, "proof", "space-admin")
            .await
            .unwrap();
        let space_hash = personal_hash(&pool, space_admin, "synthetic-space-admin").await;
        let system_hash = personal_hash(&pool, system_admin, "synthetic-system-admin").await;

        assert!(
            set_authorized(
                &pool,
                GrantActor::Personal {
                    user_id: space_admin,
                    presenting_hash: &space_hash
                },
                target_id,
                "proof",
                "reader"
            )
            .await
            .unwrap()
        );
        assert!(
            set_authorized(
                &pool,
                GrantActor::Personal {
                    user_id: system_admin,
                    presenting_hash: &system_hash
                },
                target_id,
                "proof",
                "editor"
            )
            .await
            .unwrap()
        );
        assert_eq!(
            get(&pool, target_id, "proof").await.unwrap().unwrap().role,
            "editor"
        );

        make_space(&pool, "private-proof").await;
        sqlx::query(crate::sq(
            "UPDATE spaces SET visibility='private' WHERE slug=$1",
        ))
        .bind("private-proof")
        .execute(&pool)
        .await
        .unwrap();
        assert!(
            !set_authorized(
                &pool,
                GrantActor::Personal {
                    user_id: system_admin,
                    presenting_hash: &system_hash
                },
                target_id,
                "private-proof",
                "editor"
            )
            .await
            .unwrap()
        );
        set(&pool, space_admin, "private-proof", "space-admin")
            .await
            .unwrap();
        assert!(
            set_authorized(
                &pool,
                GrantActor::Personal {
                    user_id: space_admin,
                    presenting_hash: &space_hash
                },
                target_id,
                "private-proof",
                "reader"
            )
            .await
            .unwrap()
        );
    }

    #[tokio::test]
    async fn deleted_actor_cannot_commit_a_held_permission_grant() {
        use crate::grant_authority::GrantActor;
        let pool = test_database().await;
        make_space(&pool, "proof").await;
        let actor_id = make_user(&pool, "deleted-space-admin").await;
        let target_id = make_user(&pool, "deleted-actor-target").await;
        set(&pool, actor_id, "proof", "space-admin").await.unwrap();
        let hash = personal_hash(&pool, actor_id, "synthetic-deleted-actor").await;
        crate::users::delete_preserving_admin(&pool, actor_id)
            .await
            .unwrap();

        assert!(
            !set_authorized(
                &pool,
                GrantActor::Personal {
                    user_id: actor_id,
                    presenting_hash: &hash
                },
                target_id,
                "proof",
                "editor"
            )
            .await
            .unwrap()
        );
        assert!(get(&pool, target_id, "proof").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_set_and_get() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;
        set(&pool, uid, "tech", "editor").await.unwrap();
        let perm = get(&pool, uid, "tech").await.unwrap().expect("must exist");
        assert_eq!(perm.role, "editor");
    }

    #[tokio::test]
    async fn test_upsert_overwrites_role() {
        let pool = test_database().await;
        let uid = make_user(&pool, "bob").await;
        set(&pool, uid, "tech", "author").await.unwrap();
        set(&pool, uid, "tech", "editor").await.unwrap();
        let perm = get(&pool, uid, "tech").await.unwrap().unwrap();
        assert_eq!(perm.role, "editor");
    }

    #[tokio::test]
    async fn test_get_nonexistent_returns_none() {
        let pool = test_database().await;
        let uid = make_user(&pool, "carol").await;
        assert!(get(&pool, uid, "nonexistent").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_delete_one_leaves_others() {
        let pool = test_database().await;
        let uid = make_user(&pool, "dave").await;
        set(&pool, uid, "tech", "author").await.unwrap();
        set(&pool, uid, "cooking", "author").await.unwrap();

        delete(&pool, uid, "tech").await.unwrap();

        assert!(get(&pool, uid, "tech").await.unwrap().is_none());
        assert!(get(&pool, uid, "cooking").await.unwrap().is_some());
    }

    #[tokio::test]
    async fn test_delete_all_for_user() {
        let pool = test_database().await;
        let uid = make_user(&pool, "eve").await;
        set(&pool, uid, "tech", "author").await.unwrap();
        set(&pool, uid, "cooking", "author").await.unwrap();

        delete_all_for_user(&pool, uid).await.unwrap();

        assert!(list_for_user(&pool, uid).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn has_any_write_role_true_only_with_a_write_role() {
        let pool = test_database().await;
        let uid = make_user(&pool, "grace").await;
        // No per-space rows → no write access anywhere.
        assert!(!has_any_write_role(&pool, uid).await.unwrap());
        // A reader role somewhere is still not write access.
        set(&pool, uid, "tech", "reader").await.unwrap();
        assert!(!has_any_write_role(&pool, uid).await.unwrap());
        // An author role in any space flips it true.
        set(&pool, uid, "cooking", "author").await.unwrap();
        assert!(has_any_write_role(&pool, uid).await.unwrap());
    }

    #[test]
    fn is_write_role_matches_author_and_above() {
        assert!(is_write_role("author"));
        assert!(is_write_role("editor"));
        assert!(is_write_role("space-admin"));
        assert!(!is_write_role("reader"));
        // `admin` is a system-tier role, never a per-space role row.
        assert!(!is_write_role("admin"));
        assert!(!is_write_role(""));
    }

    #[tokio::test]
    async fn has_space_admin_role_only_for_space_admin() {
        let pool = test_database().await;
        let uid = make_user(&pool, "heidi").await;
        // No row, then editor, then space-admin.
        assert!(!has_space_admin_role(&pool, uid, "tech").await.unwrap());
        set(&pool, uid, "tech", "editor").await.unwrap();
        assert!(!has_space_admin_role(&pool, uid, "tech").await.unwrap());
        set(&pool, uid, "tech", "space-admin").await.unwrap();
        assert!(has_space_admin_role(&pool, uid, "tech").await.unwrap());
        // Scoped: space-admin of tech is not space-admin of cooking.
        assert!(!has_space_admin_role(&pool, uid, "cooking").await.unwrap());
    }

    #[tokio::test]
    async fn test_list_for_user_ordered_by_space_slug() {
        let pool = test_database().await;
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
        let pool = test_database().await;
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

    // Regression: "write-path RBAC: close open-access shortcut"
    // No permission rows → DENIED (the old open-access shortcut is gone).
    #[test]
    fn regression_no_permissions_denies_write() {
        let perms: Vec<SpacePermission> = vec![];
        assert!(
            !can_write_to_space("user", &perms, "any-space"),
            "user with no space permission rows must be denied write access"
        );
        assert!(
            !can_write_to_space("admin", &perms, "any-space"),
            "admin with no space permission rows must also be denied (no auto-grant)"
        );
    }

    // Admin with explicit author+ per-space role → allowed.
    #[test]
    fn test_admin_with_space_role_allowed() {
        let perms = vec![SpacePermission {
            user_id: 1,
            space_slug: "tech".into(),
            role: "space-admin".into(),
        }];
        assert!(can_write_to_space("admin", &perms, "tech"));
    }

    // Admin with explicit per-space role on a DIFFERENT space → denied for the other space.
    #[test]
    fn test_admin_denied_for_space_without_role() {
        let perms = vec![SpacePermission {
            user_id: 1,
            space_slug: "tech".into(),
            role: "space-admin".into(),
        }];
        assert!(!can_write_to_space("admin", &perms, "other-space"));
    }

    // reader per-space role cannot write even with a row.
    #[test]
    fn regression_reader_role_cannot_write() {
        let perms = vec![SpacePermission {
            user_id: 1,
            space_slug: "tech".into(),
            role: "reader".into(),
        }];
        assert!(
            !can_write_to_space("user", &perms, "tech"),
            "reader per-space role must not grant write access"
        );
    }

    #[test]
    fn test_with_permissions_restricted_to_listed_spaces() {
        let perms = vec![SpacePermission {
            user_id: 1,
            space_slug: "tech".into(),
            role: "author".into(),
        }];
        assert!(can_write_to_space("user", &perms, "tech"));
        assert!(!can_write_to_space("user", &perms, "cooking"));
    }

    #[test]
    fn test_with_multiple_permissions() {
        let perms = vec![
            SpacePermission {
                user_id: 1,
                space_slug: "tech".into(),
                role: "author".into(),
            },
            SpacePermission {
                user_id: 1,
                space_slug: "cooking".into(),
                role: "editor".into(),
            },
        ];
        assert!(can_write_to_space("user", &perms, "tech"));
        assert!(can_write_to_space("user", &perms, "cooking"));
        assert!(!can_write_to_space("user", &perms, "music"));
    }

    // All four write-eligible per-space roles must be accepted.
    #[test]
    fn test_all_write_eligible_roles_allowed() {
        for role in &["author", "editor", "space-admin"] {
            let perms = vec![SpacePermission {
                user_id: 1,
                space_slug: "tech".into(),
                role: role.to_string(),
            }];
            assert!(
                can_write_to_space("user", &perms, "tech"),
                "per-space role '{role}' should grant write access"
            );
        }
    }

    #[tokio::test]
    async fn test_sql_injection_in_space_slug() {
        let pool = test_database().await;
        let uid = make_user(&pool, "grace").await;
        let injection = "'; DROP TABLE space_permissions; --";
        set(&pool, uid, injection, "author").await.unwrap();
        let perm = get(&pool, uid, injection)
            .await
            .unwrap()
            .expect("must survive");
        assert_eq!(perm.space_slug, injection);
        assert!(get(&pool, uid, "legit").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn has_any_role_in_space_true_for_member() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;
        set(&pool, uid, "docs", "reader").await.unwrap();
        assert!(has_any_role_in_space(&pool, uid, "docs").await.unwrap());
    }

    #[tokio::test]
    async fn has_any_role_in_space_false_for_non_member() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;
        assert!(!has_any_role_in_space(&pool, uid, "docs").await.unwrap());
    }

    #[tokio::test]
    async fn has_write_role_in_space_true_for_author_editor_admin() {
        let pool = test_database().await;
        let author_id = make_user(&pool, "author_w1").await;
        let editor_id = make_user(&pool, "editor_w1").await;
        let admin_id = make_user(&pool, "admin_w1").await;
        set(&pool, author_id, "docs", "author").await.unwrap();
        set(&pool, editor_id, "docs", "editor").await.unwrap();
        set(&pool, admin_id, "docs", "space-admin").await.unwrap();

        assert!(
            has_write_role_in_space(&pool, author_id, "docs")
                .await
                .unwrap()
        );
        assert!(
            has_write_role_in_space(&pool, editor_id, "docs")
                .await
                .unwrap()
        );
        assert!(
            has_write_role_in_space(&pool, admin_id, "docs")
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn has_write_role_in_space_false_for_reader() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;
        set(&pool, uid, "docs", "reader").await.unwrap();
        assert!(!has_write_role_in_space(&pool, uid, "docs").await.unwrap());
    }

    #[tokio::test]
    async fn has_write_role_in_space_false_for_non_member() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;
        assert!(!has_write_role_in_space(&pool, uid, "docs").await.unwrap());
    }
}
