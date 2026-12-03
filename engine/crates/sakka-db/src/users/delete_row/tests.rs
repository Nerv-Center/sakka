use super::*;
use crate::users::{Role, create};

async fn submit_key(pool: &Pool, hash: &str, owner: i64, label: &str) -> i64 {
    crate::baitai_api_keys::create_submit(
        pool,
        hash,
        label,
        crate::baitai_api_keys::SubmitScope {
            owner_user_id: owner,
            spaces: &[],
            space_scope: crate::baitai_api_keys::SpaceScope::OwnerReadable,
            instance_media: true,
        },
    )
    .await
    .unwrap()
}

/// `(id, revoked, owner)` of every key.
async fn keys(pool: &Pool) -> Vec<(i64, bool, Option<i64>)> {
    sqlx::query_as(crate::sq(
        "SELECT id, revoked, owner_user_id FROM baitai_api_keys ORDER BY id",
    ))
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn revoke(pool: &Pool, id: i64) {
    sqlx::query(crate::sq(
        "UPDATE baitai_api_keys SET revoked = TRUE WHERE id = $1",
    ))
    .bind(id)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn deleting_an_account_revokes_its_submit_keys() {
    let pool = crate::test_support::pool().await;
    let ana = create(&pool, "ana", "$2b$hash", Role::Admin).await.unwrap();
    let bo = create(&pool, "bo", "$2b$hash", Role::Admin).await.unwrap();
    let live = submit_key(&pool, "h1", ana, "ci-encoder").await;
    let earlier = submit_key(&pool, "h2", ana, "old").await;
    revoke(&pool, earlier).await;
    let other = submit_key(&pool, "h3", bo, "other").await;
    let worker = crate::baitai_api_keys::create(&pool, "h4", "worker", "gpu")
        .await
        .unwrap();

    let outcome = delete_preserving_admin(&pool, ana).await.unwrap();

    assert_eq!(
        outcome,
        PreservingDelete::Deleted(vec![RevokedSubmitKey {
            id: live,
            label: "ci-encoder".into()
        }])
    );
    assert_eq!(
        keys(&pool).await,
        [
            (live, true, None),
            (earlier, true, None),
            (other, false, Some(bo)),
            (worker, false, None)
        ]
    );
    assert_eq!(
        delete(&pool, bo).await.unwrap(),
        [RevokedSubmitKey {
            id: other,
            label: "other".into()
        }]
    );
}

#[tokio::test]
async fn the_last_admin_keeps_its_account_and_its_keys() {
    let pool = crate::test_support::pool().await;
    let ana = create(&pool, "ana", "$2b$hash", Role::Admin).await.unwrap();
    let key = submit_key(&pool, "h1", ana, "ci").await;

    assert_eq!(
        delete_preserving_admin(&pool, ana).await.unwrap(),
        PreservingDelete::LastAdmin
    );
    assert_eq!(keys(&pool).await, [(key, false, Some(ana))]);
}

/// Keys the upgrade gave to the first site administrator are revoked when that
/// administrator is deleted.
#[tokio::test]
async fn deleting_the_first_admin_revokes_the_upgraded_keys() {
    let pool = crate::test_support::pool_at_version(122).await;
    let first = create(&pool, "first-admin", "$2b$hash", Role::Admin)
        .await
        .unwrap();
    let second = create(&pool, "second-admin", "$2b$hash", Role::Admin)
        .await
        .unwrap();
    let key = crate::baitai_api_keys::create(&pool, "old-submit", "submit", "ci")
        .await
        .unwrap();
    crate::test_support::finish_migrations(&pool).await;
    assert_eq!(keys(&pool).await, [(key, false, Some(first))]);

    let outcome = delete_preserving_admin(&pool, first).await.unwrap();

    assert_eq!(
        outcome,
        PreservingDelete::Deleted(vec![RevokedSubmitKey {
            id: key,
            label: "ci".into()
        }])
    );
    assert_eq!(keys(&pool).await, [(key, true, None)]);
    assert!(
        crate::users::find_by_id(&pool, second)
            .await
            .unwrap()
            .is_some()
    );
}

/// Whether `path` holds only tests, which may delete rows directly.
fn is_test_file(path: &std::path::Path, src: &std::path::Path) -> bool {
    let relative = path.strip_prefix(src).unwrap();
    let name = relative.file_name().unwrap().to_string_lossy();
    name == "tests.rs"
        || name.ends_with("_tests.rs")
        || name.ends_with("_test.rs")
        || relative
            .parent()
            .is_some_and(|dir| dir.components().any(|part| part.as_os_str() == "tests"))
}

/// The `.rs` files under `dir` that statement `DELETE FROM users` appears in,
/// in any case and spacing.
fn files_deleting_users(dir: &std::path::Path, src: &std::path::Path, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files_deleting_users(&path, src, found);
            continue;
        }
        if path.extension().is_none_or(|ext| ext != "rs") || is_test_file(&path, src) {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap().to_lowercase();
        let words: Vec<&str> = text
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .filter(|word| !word.is_empty())
            .collect();
        if words.windows(3).any(|w| w == ["delete", "from", "users"]) {
            let relative = path.strip_prefix(src).unwrap();
            found.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
}

/// No code path deletes an account row without revoking its submit keys.
#[test]
fn only_the_shared_delete_removes_account_rows() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = Vec::new();
    files_deleting_users(&src, &src, &mut found);
    assert_eq!(found, ["users/delete_row.rs"]);
}
