//! Accounts, spaces, media and credentials for job authority tests.

use crate::Pool;

pub(crate) async fn user(pool: &Pool, name: &str, admin: bool) -> i64 {
    let role = if admin {
        crate::users::Role::Admin
    } else {
        crate::users::Role::User
    };
    crate::users::create(pool, name, "$2b$hash", role)
        .await
        .unwrap()
}

/// A session for `user`; returns the hash a request presenting it carries.
pub(crate) async fn session(pool: &Pool, user: i64) -> String {
    let raw = format!("session-{user}-{}", uuid::Uuid::new_v4());
    crate::sessions::create(pool, &raw, user, 3600)
        .await
        .unwrap();
    sakka_auth::sha256_hex(&raw)
}

pub(crate) async fn space(pool: &Pool, slug: &str, visibility: &str) {
    sqlx::query(crate::sq(
        "INSERT INTO spaces (slug, name, visibility) VALUES ($1, $1, $2)",
    ))
    .bind(slug)
    .bind(visibility)
    .execute(pool)
    .await
    .unwrap();
}

pub(crate) async fn grant(pool: &Pool, user: i64, space: &str, role: &str) {
    crate::permissions::set(pool, user, space, role)
        .await
        .unwrap();
}

pub(crate) async fn media(pool: &Pool, filename: &str, uploaded_by: Option<i64>, private: bool) {
    crate::media::upsert(
        pool,
        &crate::media::MediaRow {
            filename: filename.into(),
            content_type: "image/png".into(),
            size: 1,
            sha256: "a".repeat(64),
            uploaded_at: 1,
            uploaded_by,
            backend: "local".into(),
            is_private: private,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    crate::media::versions::ensure(pool, filename)
        .await
        .unwrap();
}

/// A submit key owned by `owner` reaching `spaces`; returns `(id, hash)`.
pub(crate) async fn submit_key(
    pool: &Pool,
    owner: i64,
    spaces: &[&str],
    instance_media: bool,
) -> (i64, String) {
    let hash = format!("key-{}", uuid::Uuid::new_v4());
    let spaces: Vec<String> = spaces.iter().map(|space| (*space).to_string()).collect();
    let id = crate::baitai_api_keys::create_submit(
        pool,
        &hash,
        "test",
        crate::baitai_api_keys::SubmitScope {
            owner_user_id: owner,
            spaces: &spaces,
            space_scope: crate::baitai_api_keys::SpaceScope::Listed,
            instance_media,
        },
    )
    .await
    .unwrap();
    (id, hash)
}

/// A submit key owned by `owner` reaching every space `owner` can read;
/// returns `(id, hash)`.
pub(crate) async fn owner_readable_key(pool: &Pool, owner: i64) -> (i64, String) {
    let hash = format!("key-{}", uuid::Uuid::new_v4());
    let id = crate::baitai_api_keys::create_submit(
        pool,
        &hash,
        "test",
        crate::baitai_api_keys::SubmitScope {
            owner_user_id: owner,
            spaces: &[],
            space_scope: crate::baitai_api_keys::SpaceScope::OwnerReadable,
            instance_media: false,
        },
    )
    .await
    .unwrap();
    (id, hash)
}

/// An admission for an AVIF encode of `filename`.
pub(crate) fn avif<'a>(
    authority: super::JobAuthority,
    presented: Option<&'a str>,
    filename: &'a str,
) -> super::Admission<'a> {
    super::Admission {
        authority,
        presented,
        media_filename: filename,
        backend: "local",
        kind: "avif",
        quality: 80,
        params_json: None,
        expected_version: None,
        expected_source: None,
        retry_of: None,
        route: super::JobRoute::Local,
    }
}
