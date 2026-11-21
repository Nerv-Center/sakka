//! Grant creation, audit failures, expiry and immutable content identity.
use super::*;
use crate::{Pool, sq};

async fn fixture() -> (Pool, i64) {
    let pool = crate::test_support::pool().await;
    let actor = crate::users::create(&pool, "investigator", "*", crate::users::Role::Admin)
        .await
        .unwrap();
    (pool, actor)
}

fn request(actor: i64, now: i64) -> NewGrant {
    NewGrant {
        actor_user_id: actor,
        actor_name: "investigator".into(),
        reference: ContentReference::Post {
            space: "vault".into(),
            category: "general".into(),
            slug: "secret".into(),
        },
        canonical_reference: "/vault/general/secret".into(),
        owner_space_key: Some("space-incarnation".into()),
        identity: "source-version-and-digest".into(),
        reason: "Investigating a reported ToS violation".into(),
        expires_at: now + 3600,
    }
}

async fn events(pool: &Pool, id: &str) -> Vec<InvestigationEvent> {
    sqlx::query_as(sq(
        "SELECT * FROM investigation_events WHERE grant_id=$1 ORDER BY id",
    ))
    .bind(id)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn grant_creation_and_request_event_commit_together() {
    let (pool, actor) = fixture().await;
    let grant = create(&pool, request(actor, 100), 100).await.unwrap();
    let recorded = events(&pool, &grant.id).await;
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].action, "requested");
    assert_eq!(recorded[0].actor_name.as_deref(), Some("investigator"));
    assert_eq!(list_for_actor(&pool, actor, 10, 0).await.unwrap().len(), 1);
    assert!(
        crate::permissions::list_for_user(&pool, actor)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn audit_failure_rolls_back_grant_and_view() {
    let (pool, actor) = fixture().await;
    reject_events(&pool).await;
    assert!(create(&pool, request(actor, 100), 100).await.is_err());
    assert!(
        list_for_actor(&pool, actor, 10, 0)
            .await
            .unwrap()
            .is_empty()
    );
    allow_events(&pool).await;
    let grant = create(&pool, request(actor, 100), 100).await.unwrap();
    reject_events(&pool).await;
    let mut tx = crate::content_references::begin_write(&pool).await.unwrap();
    assert!(record_view_in(&mut tx, &grant, actor, 101).await.is_err());
    tx.rollback().await.unwrap();
    assert_eq!(events(&pool, &grant.id).await.len(), 1);
}

#[tokio::test]
async fn exact_expiry_and_revocation_are_durable_and_idempotent() {
    let (pool, actor) = fixture().await;
    let grant = create(&pool, request(actor, 100), 100).await.unwrap();
    let mut tx = crate::content_references::begin_write(&pool).await.unwrap();
    assert!(record_view_in(&mut tx, &grant, actor, 3699).await.unwrap());
    tx.commit().await.unwrap();
    let mut tx = crate::content_references::begin_write(&pool).await.unwrap();
    assert!(!record_view_in(&mut tx, &grant, actor, 3700).await.unwrap());
    tx.commit().await.unwrap();
    cleanup(&pool, 3700).await.unwrap();
    cleanup(&pool, 3701).await.unwrap();
    end(
        &pool,
        &grant.id,
        Some(actor),
        Some("investigator"),
        "revoked",
        3701,
    )
    .await
    .unwrap();
    let row = get(&pool, &grant.id).await.unwrap().unwrap();
    assert_eq!(row.ended_at, Some(3700));
    assert_eq!(row.end_reason.as_deref(), Some("expired"));
    assert_eq!(
        events(&pool, &grant.id)
            .await
            .iter()
            .filter(|e| e.action == "expired")
            .count(),
        1
    );
    let second = create(&pool, request(actor, 4000), 4000).await.unwrap();
    end(
        &pool,
        &second.id,
        Some(actor),
        Some("investigator"),
        "revoked",
        4010,
    )
    .await
    .unwrap();
    end(
        &pool,
        &second.id,
        Some(actor),
        Some("investigator"),
        "revoked",
        4020,
    )
    .await
    .unwrap();
    assert_eq!(events(&pool, &second.id).await.len(), 2);
}

#[tokio::test]
async fn deleted_actor_keeps_historical_name_and_separate_retention() {
    let (pool, actor) = fixture().await;
    let grant = create(&pool, request(actor, 100), 100).await.unwrap();
    end(&pool, &grant.id, None, None, "revoked", 110)
        .await
        .unwrap();
    crate::users::delete(&pool, actor).await.unwrap();
    crate::audit::delete_older_than(&pool, 1).await.unwrap();
    let row = get(&pool, &grant.id).await.unwrap().unwrap();
    assert_eq!(row.actor_user_id, None);
    assert_eq!(row.actor_name, "investigator");
    cleanup(&pool, 110 + RETENTION_SECONDS).await.unwrap();
    assert!(get(&pool, &grant.id).await.unwrap().is_some());
    cleanup(&pool, 111 + RETENTION_SECONDS).await.unwrap();
    assert!(get(&pool, &grant.id).await.unwrap().is_none());
}

#[tokio::test]
async fn revision_never_returns_after_edit_restore_delete_recreate_or_rename() {
    let (pool, _) = fixture().await;
    sqlx::query("INSERT INTO posts(space,category,slug,title,date,file_mtime) VALUES('vault','general','secret','Original','2026-01-01',1)").execute(&pool).await.unwrap();
    let key = "post:vault/general/secret";
    let mut previous = revision(&pool, key).await.unwrap();
    for sql in [
        "UPDATE posts SET title='Edit' WHERE slug='secret'",
        "UPDATE posts SET title='Original' WHERE slug='secret'",
        "UPDATE posts SET slug='moved' WHERE slug='secret'",
        "UPDATE posts SET slug='secret' WHERE slug='moved'",
        "DELETE FROM posts WHERE slug='secret'",
        "INSERT INTO posts(space,category,slug,title,date,file_mtime) VALUES('vault','general','secret','Original','2026-01-01',1)",
    ] {
        sqlx::query(sql).execute(&pool).await.unwrap();
        let current = revision(&pool, key).await.unwrap();
        assert!(current > previous, "{sql}");
        previous = current;
    }
}

#[tokio::test]
async fn original_media_and_space_visibility_changes_end_grants_atomically() {
    let (pool, actor) = fixture().await;
    sqlx::query("INSERT INTO spaces(slug,name,visibility) VALUES('vault','Vault','private')")
        .execute(&pool)
        .await
        .unwrap();
    let now = sakka_content::dates::now_seconds();
    let grant = create(&pool, request(actor, now), now).await.unwrap();
    sqlx::query("UPDATE spaces SET visibility='public' WHERE slug='vault'")
        .execute(&pool)
        .await
        .unwrap();
    let changed = get(&pool, &grant.id).await.unwrap().unwrap();
    assert_eq!(changed.end_reason.as_deref(), Some("changed"));
    assert_eq!(events(&pool, &grant.id).await.len(), 2);
    sqlx::query("UPDATE spaces SET visibility='private' WHERE slug='vault'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(events(&pool, &grant.id).await.len(), 2);
    let mut media = request(actor, now);
    media.reference = ContentReference::Media {
        filename: "vault/file.txt".into(),
    };
    let media = create(&pool, media, now).await.unwrap();
    sqlx::query("INSERT INTO media(filename,content_type,size,sha256,uploaded_at,backend,is_private) VALUES('vault/file.txt','text/plain',4,'hash',1,'local',$1)").bind(true).execute(&pool).await.unwrap();
    assert_eq!(
        get(&pool, &media.id)
            .await
            .unwrap()
            .unwrap()
            .end_reason
            .as_deref(),
        Some("changed")
    );
}

#[tokio::test]
async fn content_change_rolls_back_if_its_end_event_cannot_be_saved() {
    let (pool, actor) = fixture().await;
    sqlx::query("INSERT INTO posts(space,category,slug,title,date,file_mtime) VALUES('vault','general','secret','Original','2026-01-01',1)").execute(&pool).await.unwrap();
    let original = revision(&pool, "post:vault/general/secret").await.unwrap();
    let now = sakka_content::dates::now_seconds();
    let grant = create(&pool, request(actor, now), now).await.unwrap();
    reject_events(&pool).await;
    assert!(
        sqlx::query("UPDATE posts SET title='Changed' WHERE slug='secret'")
            .execute(&pool)
            .await
            .is_err()
    );
    assert_eq!(
        revision(&pool, "post:vault/general/secret").await.unwrap(),
        original
    );
    assert!(
        get(&pool, &grant.id)
            .await
            .unwrap()
            .unwrap()
            .ended_at
            .is_none()
    );
    let title: String = sqlx::query_scalar("SELECT title FROM posts WHERE slug='secret'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(title, "Original");
}

#[tokio::test]
async fn admission_bounds_count_unicode_and_reject_non_admin_accounts() {
    let (pool, actor) = fixture().await;
    crate::users::create(
        &pool,
        "spare-admin",
        "synthetic-hash",
        crate::users::Role::Admin,
    )
    .await
    .unwrap();
    for reason in [" ".repeat(30), "界".repeat(19), "x".repeat(1001)] {
        let mut input = request(actor, 100);
        input.reason = reason;
        assert!(create(&pool, input, 100).await.is_err());
    }
    for expiry in [100, 99, 3701] {
        let mut input = request(actor, 100);
        input.expires_at = expiry;
        assert!(create(&pool, input, 100).await.is_err());
    }
    let mut input = request(actor, 100);
    input.reason = "界".repeat(20);
    assert!(create(&pool, input, 100).await.is_ok());
    crate::users::update_role(&pool, actor, crate::users::Role::User)
        .await
        .unwrap();
    assert!(create(&pool, request(actor, 100), 100).await.is_err());
}

async fn reject_events(pool: &Pool) {
    #[cfg(feature = "sqlite")]
    sqlx::raw_sql("CREATE TRIGGER reject_event BEFORE INSERT ON investigation_events BEGIN SELECT RAISE(ABORT,'fixture audit failure'); END").execute(pool).await.unwrap();
    #[cfg(feature = "postgres")]
    sqlx::raw_sql("CREATE FUNCTION reject_investigation_event() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'fixture audit failure'; END; $$; CREATE TRIGGER reject_event BEFORE INSERT ON investigation_events FOR EACH ROW EXECUTE FUNCTION reject_investigation_event();").execute(pool).await.unwrap();
}

async fn allow_events(pool: &Pool) {
    #[cfg(feature = "sqlite")]
    sqlx::raw_sql("DROP TRIGGER reject_event")
        .execute(pool)
        .await
        .unwrap();
    #[cfg(feature = "postgres")]
    sqlx::raw_sql("DROP TRIGGER reject_event ON investigation_events; DROP FUNCTION reject_investigation_event();").execute(pool).await.unwrap();
}
