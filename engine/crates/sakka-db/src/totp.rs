use super::Pool;
use anyhow::Result;

#[cfg(test)]
mod enrollment_tests;

/// Outcome of checking the presenting credential before TOTP enrollment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TotpEnrollmentOutcome {
    Created,
    CredentialRevoked,
    AlreadyEnrolled,
}

/// Enroll only while the presenting personal session or API token is active.
/// The user-row lock serializes this insert with password replacement and its
/// revocation of all sessions and personal tokens.
pub async fn enroll_secret_if_credential_active(
    pool: &Pool,
    user_id: i64,
    presenting_hash: &str,
    secret: &str,
) -> Result<TotpEnrollmentOutcome> {
    let mut tx = pool.begin().await?;
    if !crate::users::lock_active_credential(&mut tx, user_id, presenting_hash).await? {
        tx.rollback().await?;
        return Ok(TotpEnrollmentOutcome::CredentialRevoked);
    }
    let now = sakka_content::dates::now_seconds();
    let inserted = sqlx::query(crate::sq(
        "INSERT INTO user_totp (user_id, secret, created_at) VALUES ($1, $2, $3)
         ON CONFLICT(user_id) DO NOTHING",
    ))
    .bind(user_id)
    .bind(secret)
    .bind(now)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;
    if !inserted {
        tx.rollback().await?;
        return Ok(TotpEnrollmentOutcome::AlreadyEnrolled);
    }
    tx.commit().await?;
    Ok(TotpEnrollmentOutcome::Created)
}

/// Enrol a new authenticator without replacing an existing second factor.
/// Returns false when another setup has already enrolled this account.
pub async fn enroll_secret(pool: &Pool, user_id: i64, secret: &str) -> Result<bool> {
    let now = sakka_content::dates::now_seconds();
    let result = sqlx::query(crate::sq(
        "INSERT INTO user_totp (user_id, secret, created_at) VALUES ($1, $2, $3)
         ON CONFLICT(user_id) DO NOTHING",
    ))
    .bind(user_id)
    .bind(secret)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// Retrieve the base32-encoded TOTP secret for a user, if enrolled.
pub async fn get_secret(pool: &Pool, user_id: i64) -> Result<Option<String>> {
    let row: Option<(String,)> =
        sqlx::query_as(crate::sq("SELECT secret FROM user_totp WHERE user_id = $1"))
            .bind(user_id)
            .fetch_optional(pool)
            .await?;
    Ok(row.map(|(s,)| s))
}

/// Enrol or update the TOTP secret for a user (upsert).
pub async fn set_secret(pool: &Pool, user_id: i64, secret: &str) -> Result<()> {
    let now = sakka_content::dates::now_seconds();
    sqlx::query(
        crate::sq("INSERT INTO user_totp (user_id, secret, created_at) VALUES ($1, $2, $3)
         ON CONFLICT(user_id) DO UPDATE SET secret = excluded.secret, created_at = excluded.created_at"),
    )
    .bind(user_id)
    .bind(secret)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// Remove the TOTP enrolment for a user. No-op if the user has no TOTP.
pub async fn delete(pool: &Pool, user_id: i64) -> Result<()> {
    sqlx::query(crate::sq("DELETE FROM user_totp WHERE user_id = $1"))
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Remove TOTP only while the presenting credential and verified password
/// remain current. The user lock serializes this change with password
/// replacement, which revokes the user's sessions and personal tokens.
pub async fn delete_if_credential_and_password_current(
    pool: &Pool,
    user_id: i64,
    presenting_hash: &str,
    verified_password_hash: &str,
) -> Result<bool> {
    let mut tx = pool.begin().await?;
    if !crate::users::lock_active_credential(&mut tx, user_id, presenting_hash).await? {
        tx.rollback().await?;
        return Ok(false);
    }
    let current_hash: Option<String> =
        sqlx::query_scalar(crate::sq("SELECT password_hash FROM users WHERE id = $1"))
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await?;
    if current_hash.as_deref() != Some(verified_password_hash) {
        tx.rollback().await?;
        return Ok(false);
    }
    sqlx::query(crate::sq("DELETE FROM user_totp WHERE user_id = $1"))
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    crate::audit::log_in(
        &mut tx,
        Some(user_id),
        crate::audit::actions::TOTP_REMOVE,
        Some("totp"),
        None,
        None,
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(true)
}

/// Returns `true` if the user has a TOTP secret enrolled.
pub async fn has_totp(pool: &Pool, user_id: i64) -> Result<bool> {
    let row: (i64,) = sqlx::query_as(crate::sq(
        "SELECT COUNT(*) FROM user_totp WHERE user_id = $1",
    ))
    .bind(user_id)
    .fetch_one(pool)
    .await?;
    Ok(row.0 > 0)
}

/// Returns the TOTP enrolment timestamp (unix seconds) if the user has
/// TOTP configured, `None` otherwise. `Some(_)` is equivalent to
/// `has_totp` returning `true` — both read the same row's existence, so
/// callers that need both should prefer this over calling `has_totp`
/// separately to avoid a redundant query.
pub async fn enrolled_at(pool: &Pool, user_id: i64) -> Result<Option<i64>> {
    let row: Option<(i64,)> = sqlx::query_as(crate::sq(
        "SELECT created_at FROM user_totp WHERE user_id = $1",
    ))
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(c,)| c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::pool as test_database;

    async fn make_user(pool: &Pool) -> i64 {
        crate::users::create(pool, "totpuser", "$2b$hash", crate::users::Role::User)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn test_set_and_get_secret() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        set_secret(&pool, uid, "JBSWY3DPEHPK3PXP").await.unwrap();
        let s = get_secret(&pool, uid).await.unwrap();
        assert_eq!(s.as_deref(), Some("JBSWY3DPEHPK3PXP"));
    }

    #[tokio::test]
    async fn test_get_secret_missing() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        let s = get_secret(&pool, uid).await.unwrap();
        assert!(s.is_none());
    }

    #[tokio::test]
    async fn test_has_totp() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        assert!(!has_totp(&pool, uid).await.unwrap());
        set_secret(&pool, uid, "JBSWY3DPEHPK3PXP").await.unwrap();
        assert!(has_totp(&pool, uid).await.unwrap());
    }

    #[tokio::test]
    async fn test_delete_totp() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        set_secret(&pool, uid, "JBSWY3DPEHPK3PXP").await.unwrap();
        delete(&pool, uid).await.unwrap();
        assert!(!has_totp(&pool, uid).await.unwrap());
    }

    #[tokio::test]
    async fn test_upsert_secret() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        set_secret(&pool, uid, "SECRET1").await.unwrap();
        set_secret(&pool, uid, "SECRET2").await.unwrap();
        let s = get_secret(&pool, uid).await.unwrap();
        assert_eq!(s.as_deref(), Some("SECRET2"));
    }

    // ── enrolled_at ───────────────────────────────────────────────────────

    #[tokio::test]
    async fn test_enrolled_at_none_when_not_enrolled() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        assert_eq!(enrolled_at(&pool, uid).await.unwrap(), None);
    }

    #[tokio::test]
    async fn test_enrolled_at_matches_created_at_after_setup() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        let before = sakka_content::dates::now_seconds();
        set_secret(&pool, uid, "JBSWY3DPEHPK3PXP").await.unwrap();
        let after = sakka_content::dates::now_seconds();

        let ts = enrolled_at(&pool, uid)
            .await
            .unwrap()
            .expect("must be enrolled");
        assert!(ts >= before && ts <= after);
    }

    #[tokio::test]
    async fn test_enrolled_at_none_after_delete() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        set_secret(&pool, uid, "JBSWY3DPEHPK3PXP").await.unwrap();
        assert!(enrolled_at(&pool, uid).await.unwrap().is_some());

        delete(&pool, uid).await.unwrap();
        assert_eq!(enrolled_at(&pool, uid).await.unwrap(), None);
    }
}
