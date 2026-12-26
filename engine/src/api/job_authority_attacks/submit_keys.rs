//! `/v1/baitai/submit` and `/v1/baitai/status/{id}`: submit keys that are
//! revoked, at their queue ceiling, or aimed at media they should not reach.

use super::*;

const KEY: &str = "bk_job_authority_submit";

/// A submit key reaching spaces `open` and `vault`, owned by a fresh account
/// with no role anywhere. Public `open` media is readable by that owner;
/// private `vault` media is not.
async fn submit_key(h: &Harness, raw: &str) -> i64 {
    let (owner, _) = h.user(&format!("owner-of-{raw}")).await;
    sakka_db::baitai_api_keys::create_submit(
        h.pool(),
        &crate::api::auth::sha256_hex(raw),
        "attack",
        sakka_db::baitai_api_keys::SubmitScope {
            owner_user_id: owner,
            spaces: &["open".to_string(), VAULT.to_string()],
            space_scope: sakka_db::baitai_api_keys::SpaceScope::Listed,
            instance_media: false,
        },
    )
    .await
    .unwrap()
}

/// A submit key made before keys had owners, in the shape the upgrade leaves
/// it: owned by the first site administrator (or by no one, when there was
/// none), reaching every space its owner can read and media outside any
/// space. The upgrade itself is tested in sakka-db.
async fn upgraded_key(h: &Harness, raw: &str, owner: Option<i64>) -> i64 {
    let id = sakka_db::baitai_api_keys::create(
        h.pool(),
        &crate::api::auth::sha256_hex(raw),
        "submit",
        "old",
    )
    .await
    .unwrap();
    sqlx::query(
        "UPDATE baitai_api_keys SET owner_user_id = $1, space_scope = 'owner_readable',
                instance_media = TRUE
          WHERE id = $2",
    )
    .bind(owner)
    .bind(id)
    .execute(h.pool())
    .await
    .unwrap();
    id
}

/// Private space `vault` holding `SECRET`, uploaded by its space admin.
async fn vault_secret(h: &Harness) {
    h.space(VAULT, "private").await;
    let (keeper, _) = h.admin("vault-owner").await;
    h.grant(keeper, VAULT, "space-admin").await;
    h.media(SECRET, PNG, Some(keeper), true).await;
}

/// Public space `open` holding `open/pic.png`.
async fn open_pic(h: &Harness) {
    h.space("open", "public").await;
    h.media("open/pic.png", PNG, None, false).await;
}

async fn revoke_key(h: &Harness, raw: &str) {
    sqlx::query("UPDATE baitai_api_keys SET revoked = TRUE WHERE key_hash = $1")
        .bind(crate::api::auth::sha256_hex(raw))
        .execute(h.pool())
        .await
        .unwrap();
}

async fn submit(h: &Harness, raw: &str, filename: &str) -> (StatusCode, Value) {
    h.json(
        "POST",
        "/v1/baitai/submit",
        Credential::Bearer(raw),
        json!({"kind": "avif", "media_filename": filename, "space": null, "params": null}),
    )
    .await
}

async fn job_count(h: &Harness) -> usize {
    sakka_db::baitai_jobs::list_recent(h.pool(), 2000)
        .await
        .unwrap()
        .len()
}

#[tokio::test]
async fn submit_refuses_revoked_key() {
    let h = Harness::new().await;
    submit_key(&h, KEY).await;
    open_pic(&h).await;
    revoke_key(&h, KEY).await;

    let (status, body) = submit(&h, KEY, "open/pic.png").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(job_count(&h).await, 0);
}

#[tokio::test]
async fn disabling_the_key_owner_ends_its_submissions() {
    let h = Harness::new().await;
    submit_key(&h, KEY).await;
    open_pic(&h).await;
    let (_, admin) = h.admin("admin").await;
    let owner = sakka_db::users::find_by_username(h.pool(), &format!("owner-of-{KEY}"))
        .await
        .unwrap()
        .unwrap()
        .id;
    let (status, body) = submit(&h, KEY, "open/pic.png").await;
    assert_eq!(status, StatusCode::OK, "{body}");

    for disabled in [true, false] {
        h.set_disabled(&admin, owner, disabled).await;
        let (status, body) = submit(&h, KEY, "open/pic.png").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    }
    assert_eq!(job_count(&h).await, 1);
}

#[tokio::test]
async fn submit_refuses_key_at_its_queue_ceiling() {
    let h = Harness::new().await;
    let key = submit_key(&h, KEY).await;
    open_pic(&h).await;
    let hash = crate::api::auth::sha256_hex(KEY);
    for _ in 0..sakka_db::baitai_jobs::SUBMIT_KEY_IN_FLIGHT_LIMIT {
        let outcome = sakka_db::baitai_jobs::admit(
            h.pool(),
            sakka_db::baitai_jobs::Admission {
                authority: sakka_db::baitai_jobs::JobAuthority::SubmitKey(key),
                presented: Some(&hash),
                media_filename: "open/pic.png",
                backend: "local",
                kind: "avif",
                quality: 80,
                params_json: None,
                expected_version: None,
                expected_source: None,
                retry_of: None,
                route: sakka_db::baitai_jobs::JobRoute::Local,
            },
        )
        .await
        .unwrap();
        assert!(
            matches!(outcome, sakka_db::baitai_jobs::Admit::Admitted(_)),
            "{outcome:?}"
        );
    }

    let (status, body) = submit(&h, KEY, "open/pic.png").await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert_eq!(job_count(&h).await, 1000);
}

/// A private file in a private space the key lists, but whose owner holds no
/// role there: the queued job would make a worker read the private source.
#[tokio::test]
async fn submit_refuses_key_for_private_space_media() {
    let h = Harness::new().await;
    h.space(VAULT, "private").await;
    let (owner, _) = h.admin("vault-owner").await;
    h.grant(owner, VAULT, "space-admin").await;
    h.media(SECRET, PNG, Some(owner), true).await;
    submit_key(&h, KEY).await;

    let (status, body) = submit(&h, KEY, SECRET).await;
    assert!(
        !status.is_success() && job_count(&h).await == 0,
        "submit key queued private space media: {status} {body}"
    );
}

/// The answer to a submit for a private name must not differ from the answer
/// for a name that does not exist.
#[tokio::test]
async fn submit_does_not_reveal_whether_private_media_exists() {
    let h = Harness::new().await;
    h.space(VAULT, "private").await;
    let (owner, _) = h.admin("vault-owner").await;
    h.grant(owner, VAULT, "space-admin").await;
    h.media(SECRET, PNG, Some(owner), true).await;
    submit_key(&h, KEY).await;

    let (existing, _) = submit(&h, KEY, SECRET).await;
    let (missing, _) = submit(&h, KEY, "vault/missing.png").await;
    assert_eq!(
        existing, missing,
        "submit answers differ for an existing private file and a missing one"
    );
}

#[tokio::test]
async fn queued_job_of_revoked_key_does_not_land() {
    let h = Harness::new().await;
    let (_, admin) = h.admin("worker-owner").await;
    let (_, worker) = h.worker_token(&admin, "worker").await;
    submit_key(&h, KEY).await;
    open_pic(&h).await;
    let (status, body) = submit(&h, KEY, "open/pic.png").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let id = body["job_id"].as_i64().unwrap();
    revoke_key(&h, KEY).await;

    let (status, job) = h.claim(&worker).await;
    assert_eq!(status, StatusCode::OK);
    if let Some(job) = job {
        assert_eq!(job.id, id);
        let path = h.output_path(&job);
        let wrote = h.cap_write(&job.outputs[0].url, FORGED).await;
        let completed = h.complete(&worker, &job).await;
        let landed = h.stored(&path).await.as_deref() == Some(FORGED);
        panic!(
            "revoked key's job was claimed and ran: variant write {wrote}, complete {completed}, \
             job {}, {path} written: {landed}",
            h.job(id).await.status
        );
    }
}

#[tokio::test]
async fn status_refuses_another_keys_job() {
    let h = Harness::new().await;
    submit_key(&h, KEY).await;
    submit_key(&h, "bk_job_authority_other").await;
    open_pic(&h).await;
    let (status, body) = submit(&h, KEY, "open/pic.png").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let id = body["job_id"].as_i64().unwrap();

    let (status, body) = h
        .json(
            "GET",
            &format!("/v1/baitai/status/{id}"),
            Credential::Bearer("bk_job_authority_other"),
            Value::Null,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

fn refused(status: StatusCode, jobs: usize) -> bool {
    !status.is_success() && jobs == 0
}

#[tokio::test]
async fn upgraded_key_refused_for_private_space_its_owner_cannot_read() {
    let h = Harness::new().await;
    vault_secret(&h).await;
    let (first, _) = h.admin("first-admin").await;
    upgraded_key(&h, KEY, Some(first)).await;

    let (status, body) = submit(&h, KEY, SECRET).await;
    assert!(
        refused(status, job_count(&h).await),
        "upgraded key queued private space media: {status} {body}"
    );
}

#[tokio::test]
async fn upgraded_key_submits_for_private_space_its_owner_can_read() {
    let h = Harness::new().await;
    vault_secret(&h).await;
    let (first, _) = h.admin("first-admin").await;
    h.grant(first, VAULT, "reader").await;
    upgraded_key(&h, KEY, Some(first)).await;

    let (status, body) = submit(&h, KEY, SECRET).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn upgraded_key_submits_for_public_space_media() {
    let h = Harness::new().await;
    open_pic(&h).await;
    let (first, _) = h.admin("first-admin").await;
    upgraded_key(&h, KEY, Some(first)).await;

    let (status, body) = submit(&h, KEY, "open/pic.png").await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// An upgraded key on an install without a site administrator has no owner
/// and reaches what an anonymous caller can read.
#[tokio::test]
async fn ownerless_key_reaches_public_but_not_private_space_media() {
    let h = Harness::new().await;
    vault_secret(&h).await;
    open_pic(&h).await;
    upgraded_key(&h, KEY, None).await;

    let (status, body) = submit(&h, KEY, SECRET).await;
    assert!(
        refused(status, job_count(&h).await),
        "ownerless key queued private space media: {status} {body}"
    );
    let (status, body) = submit(&h, KEY, "open/pic.png").await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// Deleting a key's owner through `DELETE /admin/users/{id}` revokes the key,
/// so it does not fall back to anonymous reach.
#[tokio::test]
async fn deleting_the_owner_revokes_the_key() {
    let h = Harness::new().await;
    open_pic(&h).await;
    let (_, site_admin) = h.admin("site-admin").await;
    let (owner, _) = h.admin("key-owner").await;
    upgraded_key(&h, KEY, Some(owner)).await;
    let (status, body) = submit(&h, KEY, "open/pic.png").await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = h
        .json(
            "DELETE",
            &format!("/admin/users/{owner}"),
            Credential::Session(&site_admin),
            Value::Null,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "delete owner: {body}");

    let (status, body) = submit(&h, KEY, "open/pic.png").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(job_count(&h).await, 1);
}

/// A key made with `--all-spaces` reaches a private space only once its owner
/// can read it.
#[tokio::test]
async fn owner_readable_key_reaches_only_spaces_its_owner_can_read() {
    let h = Harness::new().await;
    vault_secret(&h).await;
    let (owner, _) = h.user("readable-owner").await;
    sakka_db::baitai_api_keys::create_submit(
        h.pool(),
        &crate::api::auth::sha256_hex(KEY),
        "attack",
        sakka_db::baitai_api_keys::SubmitScope {
            owner_user_id: owner,
            spaces: &[],
            space_scope: sakka_db::baitai_api_keys::SpaceScope::OwnerReadable,
            instance_media: false,
        },
    )
    .await
    .unwrap();

    let (status, body) = submit(&h, KEY, SECRET).await;
    assert!(
        !status.is_success() && job_count(&h).await == 0,
        "owner-readable key queued private space media its owner cannot read: {status} {body}"
    );
    h.grant(owner, VAULT, "reader").await;
    let (status, body) = submit(&h, KEY, SECRET).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}
