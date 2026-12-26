use super::*;
use crate::cli::BaitaiKeyAction;

#[test]
fn rejects_unknown_role() {
    assert!(validate_baitai_role("submit").is_ok());
    assert!(validate_baitai_role("worker").is_ok());
    assert!(validate_baitai_role("admin").is_err());
    assert!(validate_baitai_role("").is_err());
}

fn scope(spaces: &[&str], all_spaces: bool, instance_media: bool) -> crate::cli::KeyScopeArgs {
    crate::cli::KeyScopeArgs {
        spaces: spaces.iter().map(|space| (*space).to_string()).collect(),
        all_spaces,
        instance_media,
    }
}

#[test]
fn submit_key_needs_owner_and_scope() {
    let ana = || Some("ana".to_string());
    assert!(submit_key_scope("submit", None, scope(&["news"], false, false)).is_err());
    assert!(submit_key_scope("submit", ana(), scope(&[], false, false)).is_err());
    assert!(submit_key_scope("submit", ana(), scope(&["news"], false, false)).is_ok());
    assert!(submit_key_scope("submit", ana(), scope(&[], true, false)).is_ok());
    assert!(submit_key_scope("submit", ana(), scope(&[], false, true)).is_ok());
    assert!(submit_key_scope("worker", ana(), scope(&[], false, false)).is_err());
    assert!(submit_key_scope("worker", None, scope(&[], true, false)).is_err());
    assert!(
        submit_key_scope("worker", None, scope(&[], false, false))
            .unwrap()
            .is_none()
    );
}

async fn account(pool: &sakka_db::Pool, name: &str) -> i64 {
    sakka_db::users::create(pool, name, "hash", sakka_db::users::Role::User)
        .await
        .unwrap()
}

async fn owned_key(pool: &sakka_db::Pool, hash: &str, owner: i64, spaces: &[&str]) -> i64 {
    let spaces: Vec<String> = spaces.iter().map(|space| (*space).to_string()).collect();
    sakka_db::baitai_api_keys::create_submit(
        pool,
        hash,
        "ci",
        sakka_db::baitai_api_keys::SubmitScope {
            owner_user_id: owner,
            spaces: &spaces,
            space_scope: sakka_db::baitai_api_keys::SpaceScope::Listed,
            instance_media: true,
        },
    )
    .await
    .unwrap()
}

async fn revoke(pool: &sakka_db::Pool, id: i64) {
    sqlx::query(sakka_db::sq(
        "UPDATE baitai_api_keys SET revoked = TRUE WHERE id = $1",
    ))
    .bind(id)
    .execute(pool)
    .await
    .unwrap();
}

async fn listing(pool: &sakka_db::Pool) -> String {
    apply_baitai_key(pool, BaitaiKeyAction::List).await.unwrap()
}

fn set_scope(id: i64, owner: &str, scope: crate::cli::KeyScopeArgs) -> BaitaiKeyAction {
    BaitaiKeyAction::SetScope {
        id,
        owner: owner.to_string(),
        scope,
    }
}

#[tokio::test]
async fn create_accepts_all_spaces() {
    let pool = sakka_db::test_support::pool().await;
    account(&pool, "ana").await;
    apply_baitai_key(
        &pool,
        BaitaiKeyAction::Create {
            role: "submit".into(),
            label: "ci".into(),
            owner: Some("ana".into()),
            scope: scope(&[], true, false),
        },
    )
    .await
    .unwrap();

    assert_eq!(
        listing(&pool).await,
        "1\tsubmit\tci\tana\tspaces its owner can read"
    );
}

#[tokio::test]
async fn set_scope_replaces_owner_and_scope() {
    let pool = sakka_db::test_support::pool().await;
    let ana = account(&pool, "ana").await;
    account(&pool, "bo").await;
    let id = owned_key(&pool, "h1", ana, &["news", "blog"]).await;

    let message = apply_baitai_key(&pool, set_scope(id, "bo", scope(&["docs"], false, false)))
        .await
        .unwrap();

    let line = format!("{id}\tsubmit\tci\tbo\tdocs");
    assert_eq!(message, line);
    assert_eq!(listing(&pool).await, line);
}

#[tokio::test]
async fn set_scope_refuses_worker_revoked_and_unknown_keys() {
    let pool = sakka_db::test_support::pool().await;
    let ana = account(&pool, "ana").await;
    account(&pool, "bo").await;
    let worker = sakka_db::baitai_api_keys::create(&pool, "hw", "worker", "gpu")
        .await
        .unwrap();
    let revoked = owned_key(&pool, "hr", ana, &["news"]).await;
    revoke(&pool, revoked).await;
    let before = listing(&pool).await;

    for (id, refusal) in [
        (worker, format!("baitai key {worker} is a worker key")),
        (revoked, format!("baitai key {revoked} is revoked")),
        (999, "no baitai key 999".to_string()),
    ] {
        let error = apply_baitai_key(&pool, set_scope(id, "bo", scope(&[], true, true)))
            .await
            .unwrap_err();
        assert_eq!(error.to_string(), refusal);
    }
    assert_eq!(listing(&pool).await, before);
}

#[tokio::test]
async fn set_scope_needs_an_owner_account_and_a_scope() {
    let pool = sakka_db::test_support::pool().await;
    let ana = account(&pool, "ana").await;
    let id = owned_key(&pool, "h1", ana, &["news"]).await;
    let before = listing(&pool).await;

    assert!(
        apply_baitai_key(&pool, set_scope(id, "ana", scope(&[], false, false)))
            .await
            .is_err()
    );
    assert!(
        apply_baitai_key(&pool, set_scope(id, "nobody", scope(&[], true, false)))
            .await
            .is_err()
    );
    assert_eq!(listing(&pool).await, before);
}

#[tokio::test]
async fn list_prints_owner_and_scope() {
    let pool = sakka_db::test_support::pool().await;
    assert_eq!(listing(&pool).await, "No baitai keys.");
    let ana = account(&pool, "ana").await;
    let listed = owned_key(&pool, "h1", ana, &["news", "blog"]).await;
    let worker = sakka_db::baitai_api_keys::create(&pool, "hw", "worker", "gpu")
        .await
        .unwrap();
    let ownerless = sakka_db::baitai_api_keys::create(&pool, "ho", "submit", "old")
        .await
        .unwrap();
    revoke(&pool, ownerless).await;

    assert_eq!(
        listing(&pool).await,
        format!(
            "{listed}\tsubmit\tci\tana\tblog, news, instance media\n\
             {worker}\tworker\tgpu\n\
             {ownerless}\tsubmit\told\tno owner\tno scope\trevoked"
        )
    );
}

#[tokio::test]
async fn startup_warns_once_per_ownerless_live_submit_key() {
    let pool = sakka_db::test_support::pool().await;
    assert!(submit_key_warnings(&pool).await.unwrap().is_empty());
    let ana = account(&pool, "ana").await;
    owned_key(&pool, "h1", ana, &["news"]).await;
    sakka_db::baitai_api_keys::create(&pool, "hw", "worker", "gpu")
        .await
        .unwrap();
    let revoked = sakka_db::baitai_api_keys::create(&pool, "hr", "submit", "gone")
        .await
        .unwrap();
    revoke(&pool, revoked).await;
    assert!(submit_key_warnings(&pool).await.unwrap().is_empty());

    let id = sakka_db::baitai_api_keys::create(&pool, "ho", "submit", "ci-encoder")
        .await
        .unwrap();
    assert_eq!(
        submit_key_warnings(&pool).await.unwrap(),
        [format!(
            "submit key {id} (ci-encoder) has no owner and reaches only public and unlisted \
             spaces; fix: sakka baitai-key set-scope {id} --owner <username> --all-spaces \
             --instance-media"
        )]
    );
}

#[tokio::test]
async fn a_submit_key_for_a_disabled_account_is_refused_with_the_reason() {
    let pool = sakka_db::test_support::pool().await;
    let ana = account(&pool, "ana").await;
    account(&pool, "bo").await;
    let id = owned_key(&pool, "h1", ana, &["news"]).await;
    let before = listing(&pool).await;
    sqlx::query("UPDATE users SET disabled = TRUE WHERE username = 'bo'")
        .execute(&pool)
        .await
        .unwrap();
    let create = BaitaiKeyAction::Create {
        role: "submit".into(),
        label: "ci".into(),
        owner: Some("bo".into()),
        scope: scope(&[], true, false),
    };
    for action in [create, set_scope(id, "bo", scope(&[], true, false))] {
        assert_eq!(
            apply_baitai_key(&pool, action)
                .await
                .unwrap_err()
                .to_string(),
            "the owner's account is disabled; enable the account or choose another owner"
        );
    }
    assert_eq!(listing(&pool).await, before);
}
