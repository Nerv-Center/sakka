//! Atomic open-registration admission and user creation.
//!
//! A policy close and a signup serialize on the settings row. Bootstrap and
//! invitation registration use their own authority paths.

use super::{Pool, Role};
use anyhow::Result;

/// Insert a regular account only while open registration is still enabled.
///
/// The password hash is computed before this short transaction. On SQLite an
/// immediate transaction takes the writer lock before reading the setting; on
/// PostgreSQL the row lock makes a concurrent admin close wait for this insert.
pub async fn create_if_registration_open(
    pool: &Pool,
    username: &str,
    password_hash: &str,
) -> Result<Option<i64>> {
    #[cfg(feature = "sqlite")]
    let mut connection = pool.acquire().await?;
    #[cfg(feature = "sqlite")]
    let mut tx = sqlx::Connection::begin_with(&mut *connection, "BEGIN IMMEDIATE").await?;
    #[cfg(feature = "postgres")]
    let mut tx = pool.begin().await?;
    if !registration_open_in(&mut tx).await? {
        tx.rollback().await?;
        return Ok(None);
    }

    let now = chrono::Utc::now().timestamp();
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
    Ok(Some(id))
}

/// Check open registration while holding the caller's write transaction.
/// An absent row denies creation; an existing PostgreSQL row stays locked
/// until the caller commits or rolls back.
pub(crate) async fn registration_open_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
) -> Result<bool> {
    #[cfg(feature = "sqlite")]
    let policy_sql = "SELECT value FROM settings WHERE key='registration_open'";
    #[cfg(feature = "postgres")]
    let policy_sql = "SELECT value FROM settings WHERE key='registration_open' FOR UPDATE";
    let open: Option<String> = sqlx::query_scalar(policy_sql)
        .fetch_optional(&mut **tx)
        .await?;
    Ok(open.is_some_and(|value| value.trim() == "true"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn closed_registration_cannot_insert_a_user() {
        let pool = crate::test_support::pool().await;
        crate::settings::set(&pool, crate::settings::REGISTRATION_OPEN, "false")
            .await
            .unwrap();
        assert_eq!(
            create_if_registration_open(&pool, "blocked-signup", "hash")
                .await
                .unwrap(),
            None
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
        let id = create_if_registration_open(&pool, "accepted-signup", "hash")
            .await
            .unwrap()
            .unwrap();
        let user = crate::users::find_by_id(&pool, id).await.unwrap().unwrap();
        assert_eq!(user.role, "user");
    }
}
