use super::*;
use crate::grant_authority::GrantActor;

async fn actor(pool: &crate::Pool, name: &str, role: crate::users::Role) -> (i64, String) {
    let id = crate::users::create(pool, name, "hash", role)
        .await
        .unwrap();
    let hash = sakka_auth::sha256_hex(name);
    crate::api_tokens::create(pool, id, name, &hash, "user", None)
        .await
        .unwrap();
    (id, hash)
}

async fn row(pool: &crate::Pool, slug: &str) -> crate::spaces::SpaceRow {
    sqlx::query(crate::sq(
        "INSERT INTO spaces(slug,name,visibility) VALUES('seed','Seed','public')",
    ))
    .execute(pool)
    .await
    .unwrap();
    row_from_seed(pool, slug).await
}

async fn row_from_seed(pool: &crate::Pool, slug: &str) -> crate::spaces::SpaceRow {
    let mut row = crate::spaces::get(pool, "seed").await.unwrap().unwrap();
    row.slug = slug.into();
    row.name = "Created".into();
    row
}

#[tokio::test]
async fn current_admin_creates_space_grant_theme_and_category_together() {
    let pool = crate::test_support::pool().await;
    let (id, hash) = actor(&pool, "create-admin", crate::users::Role::Admin).await;
    let row = row(&pool, "new-space").await;
    let BeginSpaceCreate::Granted(mut writer) = begin(
        &pool,
        GrantActor::Personal {
            user_id: id,
            presenting_hash: &hash,
        },
    )
    .await
    .unwrap() else {
        panic!("current admin denied")
    };
    assert!(writer.insert(&row, id, Some("vanilla-base")).await.unwrap());
    writer.commit().await.unwrap();
    assert!(
        crate::spaces::get(&pool, "new-space")
            .await
            .unwrap()
            .is_some()
    );
    assert_eq!(
        crate::permissions::get(&pool, id, "new-space")
            .await
            .unwrap()
            .unwrap()
            .role,
        "space-admin"
    );
    assert_eq!(
        crate::theme_assignments::get(&pool, "space.new-space")
            .await
            .unwrap()
            .as_deref(),
        Some("vanilla-base")
    );
    assert!(
        crate::categories::get(&pool, "new-space", "general")
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn revoked_token_and_demoted_admin_cannot_start_creation() {
    let pool = crate::test_support::pool().await;
    let (id, hash) = actor(&pool, "revoked-create-admin", crate::users::Role::Admin).await;
    let token_id = crate::api_tokens::find_by_hash(&pool, &hash)
        .await
        .unwrap()
        .unwrap()
        .id;
    crate::api_tokens::delete(&pool, token_id).await.unwrap();
    assert!(matches!(
        begin(
            &pool,
            GrantActor::Personal {
                user_id: id,
                presenting_hash: &hash
            }
        )
        .await
        .unwrap(),
        BeginSpaceCreate::CredentialRevoked
    ));
    let (id, hash) = actor(&pool, "demoted-create-admin", crate::users::Role::Admin).await;
    sqlx::query(crate::sq("UPDATE users SET role='user' WHERE id=$1"))
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(matches!(
        begin(
            &pool,
            GrantActor::Personal {
                user_id: id,
                presenting_hash: &hash
            }
        )
        .await
        .unwrap(),
        BeginSpaceCreate::AuthorityRevoked
    ));
}

#[tokio::test]
async fn revoked_session_cannot_start_creation() {
    let pool = crate::test_support::pool().await;
    let id = crate::users::create(
        &pool,
        "revoked-create-session",
        "hash",
        crate::users::Role::Admin,
    )
    .await
    .unwrap();
    let token = "synthetic-create-session";
    crate::sessions::create(&pool, token, id, 3600)
        .await
        .unwrap();
    crate::sessions::delete(&pool, token).await.unwrap();
    assert!(matches!(
        begin(
            &pool,
            GrantActor::Personal {
                user_id: id,
                presenting_hash: &sakka_auth::sha256_hex(token),
            }
        )
        .await
        .unwrap(),
        BeginSpaceCreate::CredentialRevoked
    ));
}

#[cfg(feature = "sqlite")]
#[tokio::test]
async fn duplicate_and_late_failure_leave_no_partial_space() {
    let pool = crate::test_support::pool().await;
    let (id, hash) = actor(&pool, "duplicate-create-admin", crate::users::Role::Admin).await;
    let row = row(&pool, "seed").await;
    let BeginSpaceCreate::Granted(mut writer) = begin(
        &pool,
        GrantActor::Personal {
            user_id: id,
            presenting_hash: &hash,
        },
    )
    .await
    .unwrap() else {
        panic!("current admin denied")
    };
    assert!(!writer.insert(&row, id, Some("vanilla-base")).await.unwrap());
    writer.commit().await.unwrap();
    assert!(
        crate::theme_assignments::get(&pool, "space.seed")
            .await
            .unwrap()
            .is_none()
    );

    let mut row = row_from_seed(&pool, "late-failure").await;
    row.description = Some("rollback proof".into());
    sqlx::query("CREATE TRIGGER deny_general BEFORE INSERT ON categories WHEN NEW.space='late-failure' BEGIN SELECT RAISE(FAIL, 'synthetic category failure'); END")
        .execute(&pool).await.unwrap();
    let BeginSpaceCreate::Granted(mut writer) = begin(
        &pool,
        GrantActor::Personal {
            user_id: id,
            presenting_hash: &hash,
        },
    )
    .await
    .unwrap() else {
        panic!("current admin denied")
    };
    assert!(writer.insert(&row, id, Some("vanilla-base")).await.is_err());
    drop(writer);
    assert!(
        crate::spaces::get(&pool, "late-failure")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        crate::permissions::get(&pool, id, "late-failure")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        crate::theme_assignments::get(&pool, "space.late-failure")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        crate::categories::get(&pool, "late-failure", "general")
            .await
            .unwrap()
            .is_none()
    );
    let references: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM content_references WHERE kind='space' AND slug='late-failure'",
    ))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(references, 0);
}
