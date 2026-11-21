use super::{Pool, q};
use crate::users::RegistrationAdmission;
use anyhow::Result;
use sakka_auth::{
    NetworkZone,
    mac::{MacDecision, MfaRequirement},
};

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct OidcIdentityRow {
    pub id: i64,
    pub user_id: i64,
    pub provider: String,
    pub subject: String,
    pub created_at: i64,
}

/// Find the local user_id for a given (provider, subject) pair.
/// Returns `None` if no account is linked.
pub async fn find_by_subject(pool: &Pool, provider: &str, subject: &str) -> Result<Option<i64>> {
    let row: Option<(i64,)> = sqlx::query_as(crate::sq(
        "SELECT user_id FROM oidc_identities WHERE provider = $1 AND subject = $2",
    ))
    .bind(provider)
    .bind(subject)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(id,)| id))
}

/// Link an external (provider, subject) identity to an existing user.
pub async fn link(pool: &Pool, user_id: i64, provider: &str, subject: &str) -> Result<()> {
    let now = sakka_content::dates::now_seconds();
    sqlx::query(
        crate::sq("INSERT INTO oidc_identities (user_id, provider, subject, created_at) VALUES ($1, $2, $3, $4)"),
    )
    .bind(user_id)
    .bind(provider)
    .bind(subject)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// Create a first-time OIDC identity only while open registration is current.
/// The policy check, local account, and provider link commit together.
pub async fn create_if_registration_open(
    pool: &Pool,
    username: &str,
    provider: &str,
    subject: &str,
    zone: NetworkZone,
) -> Result<RegistrationAdmission> {
    let mut tx = crate::begin_write(pool).await?;
    if !crate::users::registration_open_in(&mut tx).await? {
        return Ok(RegistrationAdmission::Closed);
    }
    match crate::users::role_mac_decision_in(&mut tx, "user", zone).await? {
        MacDecision::Deny => return Ok(RegistrationAdmission::ZoneDenied),
        MacDecision::Allow(MfaRequirement::Required) => {
            return Ok(RegistrationAdmission::MfaRequired);
        }
        MacDecision::Allow(_) => {}
    }
    let now = sakka_content::dates::now_seconds();
    let id = sqlx::query_scalar::<_, i64>(crate::sq(
        "INSERT INTO users (username, password_hash, role, created_at, updated_at)
         VALUES ($1, '*', 'user', $2, $2) RETURNING id",
    ))
    .bind(username)
    .bind(now)
    .fetch_one(&mut **tx)
    .await?;
    sqlx::query(crate::sq(
        "INSERT INTO oidc_identities (user_id, provider, subject, created_at)
         VALUES ($1, $2, $3, $4)",
    ))
    .bind(id)
    .bind(provider)
    .bind(subject)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    tx.commit().await?;
    Ok(RegistrationAdmission::Created(id))
}

/// List all OIDC identities linked to a user.
pub async fn list_for_user(pool: &Pool, user_id: i64) -> Result<Vec<OidcIdentityRow>> {
    let rows = sqlx::query_as::<_, OidcIdentityRow>(crate::sq(
        "SELECT * FROM oidc_identities WHERE user_id = $1 ORDER BY created_at ASC",
    ))
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Batch-load distinct provider names for a set of user IDs.
pub async fn providers_for_users(
    pool: &Pool,
    user_ids: &[i64],
) -> Result<std::collections::HashMap<i64, Vec<String>>> {
    use std::collections::HashMap;
    if user_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let placeholders: Vec<String> = (1..=user_ids.len()).map(|i| format!("${i}")).collect();
    let raw = format!(
        "SELECT user_id, provider FROM oidc_identities WHERE user_id IN ({}) ORDER BY provider",
        placeholders.join(", "),
    );
    let sql = q(&raw);
    let mut query = sqlx::query_as::<_, (i64, String)>(sqlx::AssertSqlSafe(sql));
    for &id in user_ids {
        query = query.bind(id);
    }
    let rows = query.fetch_all(pool).await?;
    let mut map: HashMap<i64, Vec<String>> = HashMap::new();
    for (uid, provider) in rows {
        map.entry(uid).or_default().push(provider);
    }
    Ok(map)
}

/// Unlink a provider from a user (remove the identity row).
pub async fn unlink(pool: &Pool, user_id: i64, provider: &str) -> Result<bool> {
    let result = sqlx::query(crate::sq(
        "DELETE FROM oidc_identities WHERE user_id = $1 AND provider = $2",
    ))
    .bind(user_id)
    .bind(provider)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::pool as test_database;

    async fn make_user(pool: &Pool) -> i64 {
        crate::users::create(pool, "oidcuser", "$2b$hash", crate::users::Role::User)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn test_link_and_find() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        link(&pool, uid, "github", "gh|12345").await.unwrap();
        let found = find_by_subject(&pool, "github", "gh|12345").await.unwrap();
        assert_eq!(found, Some(uid));
    }

    #[tokio::test]
    async fn test_find_missing_returns_none() {
        let pool = test_database().await;
        let found = find_by_subject(&pool, "github", "unknown").await.unwrap();
        assert!(found.is_none());
    }

    #[tokio::test]
    async fn test_list_for_user() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        link(&pool, uid, "github", "gh|1").await.unwrap();
        link(&pool, uid, "google", "goog|2").await.unwrap();
        let ids = list_for_user(&pool, uid).await.unwrap();
        assert_eq!(ids.len(), 2);
    }

    #[tokio::test]
    async fn test_unlink() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        link(&pool, uid, "github", "gh|1").await.unwrap();
        let removed = unlink(&pool, uid, "github").await.unwrap();
        assert!(removed);
        assert!(
            find_by_subject(&pool, "github", "gh|1")
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn test_providers_for_users() {
        let pool = test_database().await;
        let uid1 = make_user(&pool).await;
        // second user needs a different username
        crate::users::create(&pool, "user2", "$2b$hash", crate::users::Role::User)
            .await
            .unwrap();
        let uid2 = uid1 + 1;
        link(&pool, uid1, "github", "gh|1").await.unwrap();
        link(&pool, uid1, "google", "goog|1").await.unwrap();
        link(&pool, uid2, "github", "gh|2").await.unwrap();

        let map = providers_for_users(&pool, &[uid1, uid2]).await.unwrap();
        assert_eq!(map[&uid1], vec!["github", "google"]);
        assert_eq!(map[&uid2], vec!["github"]);

        // User with no OIDC identities
        let uid3 = crate::users::create(&pool, "user3", "$2b$hash", crate::users::Role::User)
            .await
            .unwrap();
        let map2 = providers_for_users(&pool, &[uid3]).await.unwrap();
        assert!(!map2.contains_key(&uid3));

        // Empty input
        let empty = providers_for_users(&pool, &[]).await.unwrap();
        assert!(empty.is_empty());
    }

    #[tokio::test]
    async fn test_unique_constraint() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        link(&pool, uid, "github", "gh|1").await.unwrap();
        let dup = link(&pool, uid, "github", "gh|1").await;
        assert!(
            dup.is_err(),
            "duplicate (provider, subject) must be rejected"
        );
    }

    #[tokio::test]
    async fn new_oidc_identity_obeys_closed_registration_atomically() {
        let pool = test_database().await;
        crate::settings::delete(&pool, crate::settings::REGISTRATION_OPEN)
            .await
            .unwrap();
        assert_eq!(
            create_if_registration_open(
                &pool,
                "missing-policy-oidc",
                "test",
                "missing-sub",
                NetworkZone::Local
            )
            .await
            .unwrap(),
            RegistrationAdmission::Closed
        );
        assert!(
            crate::users::find_by_username(&pool, "missing-policy-oidc")
                .await
                .unwrap()
                .is_none()
        );
        crate::settings::set(&pool, crate::settings::REGISTRATION_OPEN, "false")
            .await
            .unwrap();
        assert_eq!(
            create_if_registration_open(
                &pool,
                "closed-oidc",
                "test",
                "closed-sub",
                NetworkZone::Local
            )
            .await
            .unwrap(),
            RegistrationAdmission::Closed
        );
        assert!(
            crate::users::find_by_username(&pool, "closed-oidc")
                .await
                .unwrap()
                .is_none()
        );
        assert_eq!(
            find_by_subject(&pool, "test", "closed-sub").await.unwrap(),
            None
        );

        crate::settings::set(&pool, crate::settings::REGISTRATION_OPEN, "true")
            .await
            .unwrap();
        let RegistrationAdmission::Created(id) =
            create_if_registration_open(&pool, "open-oidc", "test", "open-sub", NetworkZone::Local)
                .await
                .unwrap()
        else {
            panic!("local OIDC enrollment should succeed")
        };
        assert_eq!(
            find_by_subject(&pool, "test", "open-sub").await.unwrap(),
            Some(id)
        );

        assert!(
            create_if_registration_open(
                &pool,
                "orphan-oidc",
                "test",
                "open-sub",
                NetworkZone::Local
            )
            .await
            .is_err()
        );
        assert!(
            crate::users::find_by_username(&pool, "orphan-oidc")
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn oidc_enrollment_waits_for_registration_close() {
        let pool = test_database().await;
        crate::settings::set(&pool, crate::settings::REGISTRATION_OPEN, "true")
            .await
            .unwrap();
        let mut close = crate::begin_write(&pool).await.unwrap();
        sqlx::query(crate::sq(
            "UPDATE settings SET value='false' WHERE key='registration_open'",
        ))
        .execute(&mut **close)
        .await
        .unwrap();
        let other_pool = pool.clone();
        let mut enrolling = tokio::spawn(async move {
            create_if_registration_open(
                &other_pool,
                "late-oidc",
                "test",
                "late-sub",
                NetworkZone::Local,
            )
            .await
        });
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(150), &mut enrolling)
                .await
                .is_err(),
            "enrollment passed a registration close before it committed"
        );
        close.commit().await.unwrap();
        assert_eq!(
            enrolling.await.unwrap().unwrap(),
            RegistrationAdmission::Closed
        );
        assert!(
            crate::users::find_by_username(&pool, "late-oidc")
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn oidc_enrollment_rechecks_network_policy_before_insert() {
        let pool = test_database().await;
        crate::settings::set(&pool, crate::settings::REGISTRATION_OPEN, "true")
            .await
            .unwrap();
        crate::settings::set(
            &pool,
            crate::settings::MAC_CONFIG,
            r#"{"roles":{"user":{"wan":{"allowed":false}}},"users":{}}"#,
        )
        .await
        .unwrap();

        assert_eq!(
            create_if_registration_open(
                &pool,
                "late-mac-oidc",
                "test",
                "late-mac-sub",
                NetworkZone::Wan
            )
            .await
            .unwrap(),
            RegistrationAdmission::ZoneDenied,
            "a callback that passed an earlier allow must obey the current deny"
        );
        assert!(
            crate::users::find_by_username(&pool, "late-mac-oidc")
                .await
                .unwrap()
                .is_none()
        );
        assert_eq!(
            find_by_subject(&pool, "test", "late-mac-sub")
                .await
                .unwrap(),
            None
        );
    }

    #[tokio::test]
    async fn oidc_enrollment_rejects_required_mfa_and_malformed_policy() {
        let pool = test_database().await;
        crate::settings::set(&pool, crate::settings::REGISTRATION_OPEN, "true")
            .await
            .unwrap();
        crate::settings::set(
            &pool,
            crate::settings::MAC_CONFIG,
            r#"{"roles":{"user":{"wan":{"mfa":"required"}}}}"#,
        )
        .await
        .unwrap();
        assert_eq!(
            create_if_registration_open(&pool, "mfa-oidc", "test", "mfa-sub", NetworkZone::Wan)
                .await
                .unwrap(),
            RegistrationAdmission::MfaRequired
        );
        crate::settings::set(&pool, crate::settings::MAC_CONFIG, "{")
            .await
            .unwrap();
        assert!(
            create_if_registration_open(
                &pool,
                "malformed-oidc",
                "test",
                "malformed-sub",
                NetworkZone::Wan
            )
            .await
            .is_err()
        );
        for (username, subject) in [("mfa-oidc", "mfa-sub"), ("malformed-oidc", "malformed-sub")] {
            assert!(
                crate::users::find_by_username(&pool, username)
                    .await
                    .unwrap()
                    .is_none()
            );
            assert_eq!(find_by_subject(&pool, "test", subject).await.unwrap(), None);
        }
    }
}
