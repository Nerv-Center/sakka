//! Atomic open-registration admission and user creation.
//!
//! A policy close and a signup serialize on the settings row. Bootstrap and
//! invitation registration use their own authority paths.

use super::{Pool, Role};
use anyhow::Result;
use sakka_auth::{
    NetworkZone,
    mac::{MacConfig, MacDecision, MfaRequirement},
};

/// Result of an open-registration attempt after reading current policy.
#[derive(Debug, PartialEq, Eq)]
pub enum RegistrationAdmission {
    Created(i64),
    Closed,
    ZoneDenied,
    MfaRequired,
}

/// Insert a regular account only while open registration is still enabled.
///
/// The password hash is computed before this short transaction. On SQLite an
/// immediate transaction takes the writer lock before reading the setting; on
/// PostgreSQL the row lock makes a concurrent admin close wait for this insert.
pub async fn create_if_registration_open(
    pool: &Pool,
    username: &str,
    password_hash: &str,
    zone: NetworkZone,
) -> Result<RegistrationAdmission> {
    #[cfg(feature = "sqlite")]
    let mut connection = pool.acquire().await?;
    #[cfg(feature = "sqlite")]
    let mut tx = sqlx::Connection::begin_with(&mut *connection, "BEGIN IMMEDIATE").await?;
    #[cfg(feature = "postgres")]
    let mut tx = pool.begin().await?;
    if !registration_open_in(&mut tx).await? {
        tx.rollback().await?;
        return Ok(RegistrationAdmission::Closed);
    }

    let rejected = match role_mac_decision_in(&mut tx, Role::User.as_str(), zone).await? {
        MacDecision::Deny => Some(RegistrationAdmission::ZoneDenied),
        MacDecision::Allow(MfaRequirement::Required) => Some(RegistrationAdmission::MfaRequired),
        MacDecision::Allow(_) => None,
    };
    if let Some(reason) = rejected {
        tx.rollback().await?;
        return Ok(reason);
    }

    let now = sakka_content::dates::now_seconds();
    let id = sqlx::query_scalar::<_, i64>(crate::sq(
        "INSERT INTO users (username, password_hash, role, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5)
         RETURNING id",
    ))
    .bind(username)
    .bind(password_hash)
    .bind(Role::User.as_str())
    .bind(now)
    .bind(now)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(RegistrationAdmission::Created(id))
}

/// Check open registration while holding the caller's write transaction.
/// An absent row denies creation; an existing PostgreSQL row stays locked
/// until the caller commits or rolls back.
pub(crate) async fn registration_open_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
) -> Result<bool> {
    Ok(registration_policy_row_in(tx)
        .await?
        .is_some_and(|value| value.trim() == "true"))
}

/// Lock and read the seeded registration setting. Invitation redemption uses
/// the row as a shared policy lock even when open registration is disabled.
pub(crate) async fn registration_policy_row_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
) -> Result<Option<String>> {
    #[cfg(feature = "sqlite")]
    let policy_sql = "SELECT value FROM settings WHERE key='registration_open'";
    #[cfg(feature = "postgres")]
    let policy_sql = "SELECT value FROM settings WHERE key='registration_open' FOR UPDATE";
    sqlx::query_scalar(policy_sql)
        .fetch_optional(&mut **tx)
        .await
        .map_err(Into::into)
}

/// Take the admission policy lock shared and read the registration setting.
/// Admissions use this row as their policy lock: on PostgreSQL they hold it
/// shared, so sign-ins do not wait for each other, while policy and firewall
/// writers take it exclusively. On SQLite the immediate write transaction
/// already orders every writer.
pub(crate) async fn admission_policy_shared_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
) -> Result<Option<String>> {
    #[cfg(feature = "sqlite")]
    let policy_sql = "SELECT value FROM settings WHERE key='registration_open'";
    #[cfg(feature = "postgres")]
    let policy_sql = "SELECT value FROM settings WHERE key='registration_open' FOR SHARE";
    sqlx::query_scalar(policy_sql)
        .fetch_optional(&mut **tx)
        .await
        .map_err(Into::into)
}

/// Read the current role policy in the caller's write transaction. New users
/// cannot have per-user overrides, and malformed settings fail closed.
pub(crate) async fn role_mac_decision_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    role: &str,
    zone: NetworkZone,
) -> Result<MacDecision> {
    let config: MacConfig = crate::mac::load_config_in(tx).await?;
    let role_config = MacConfig {
        roles: config.roles,
        ..Default::default()
    };
    Ok(sakka_auth::mac::enforce_admin_nonlocal_mfa(
        role_config.evaluate(0, role, zone),
        role,
        zone,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sakka_auth::NetworkZone;

    #[tokio::test]
    async fn closed_registration_cannot_insert_a_user() {
        let pool = crate::test_support::pool().await;
        crate::settings::set(&pool, crate::settings::REGISTRATION_OPEN, "false")
            .await
            .unwrap();
        assert_eq!(
            create_if_registration_open(&pool, "blocked-signup", "hash", NetworkZone::Local)
                .await
                .unwrap(),
            RegistrationAdmission::Closed
        );
        assert!(
            crate::users::find_by_username(&pool, "blocked-signup")
                .await
                .unwrap()
                .is_none()
        );
        crate::settings::set(&pool, crate::settings::REGISTRATION_OPEN, "true")
            .await
            .unwrap();
        let RegistrationAdmission::Created(id) =
            create_if_registration_open(&pool, "accepted-signup", "hash", NetworkZone::Local)
                .await
                .unwrap()
        else {
            panic!("open local registration should succeed")
        };
        let user = crate::users::find_by_id(&pool, id).await.unwrap().unwrap();
        assert_eq!(user.role, "user");
    }

    #[tokio::test]
    async fn open_registration_rechecks_network_policy_before_insert() {
        let pool = crate::test_support::pool().await;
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
            create_if_registration_open(&pool, "wan-denied", "hash", NetworkZone::Wan)
                .await
                .unwrap(),
            RegistrationAdmission::ZoneDenied
        );
        assert!(
            crate::users::find_by_username(&pool, "wan-denied")
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn open_registration_rejects_required_mfa_and_malformed_policy() {
        let pool = crate::test_support::pool().await;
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
            create_if_registration_open(&pool, "needs-mfa", "hash", NetworkZone::Wan)
                .await
                .unwrap(),
            RegistrationAdmission::MfaRequired
        );
        crate::settings::set(&pool, crate::settings::MAC_CONFIG, "{")
            .await
            .unwrap();
        assert!(
            create_if_registration_open(&pool, "invalid-policy", "hash", NetworkZone::Wan)
                .await
                .is_err()
        );
        for username in ["needs-mfa", "invalid-policy"] {
            assert!(
                crate::users::find_by_username(&pool, username)
                    .await
                    .unwrap()
                    .is_none()
            );
        }
    }
}
