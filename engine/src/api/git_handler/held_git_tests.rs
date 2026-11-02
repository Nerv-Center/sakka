//! Git reads and writes wait for the repository without holding the runtime thread.
//!
//! libgit2 opens a repository's `config` when it opens the repository, so a
//! FIFO there holds every Git call until another task on the runtime lets it
//! through. The FIFO yields an empty config, which libgit2 accepts.
use super::*;
use crate::api::rbac_http_test::{create_test_user, make_state, seed_post_with_file, seed_space};
use crate::test_fifo::assert_opens_off_runtime;

/// An operator admin, and a public space whose `held` post is committed to a
/// `fixture` mirror, with that commit's id and the admin's session headers.
async fn mirrored_post(
    space: &str,
) -> (
    tempfile::TempDir,
    Arc<AppState>,
    AuthUser,
    HeaderMap,
    String,
) {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), space, "public").await;
    let (id, session) =
        create_test_user(&state.pool, "git-operator", sakka_db::users::Role::Admin).await;
    sakka_db::operators::grant(&state.pool, id).await.unwrap();
    seed_post_with_file(
        &state.pool,
        tmp.path(),
        space,
        "general",
        "held",
        id,
        false,
        "public",
    )
    .await;
    sqlx::query(sakka_db::sq(
        "UPDATE spaces SET git_remote = 'fixture' WHERE slug = $1",
    ))
    .bind(space)
    .execute(&state.pool)
    .await
    .unwrap();
    let source = format!("content/{space}/general/held.typ");
    let version = sakka_git::commit_to_codename(tmp.path(), "fixture", &[source.as_str()], "Seed")
        .unwrap()
        .unwrap()
        .to_string();
    let user = AuthUser {
        id,
        username: "git-operator".into(),
        role: "admin".into(),
    };
    let mut headers = HeaderMap::new();
    let cookie = format!("sakka_session={session}");
    headers.insert("cookie", cookie.parse().unwrap());
    (tmp, state, user, headers, version)
}

#[tokio::test]
async fn history_version_and_diff_read_the_mirror_off_the_runtime_thread() {
    let (tmp, state, user, _, version) = mirrored_post("held-history").await;
    let config = tmp.path().join(".repos/fixture/.git/config");
    let post = || Path(("held-history".into(), "general".into(), "held".into()));
    let at = || {
        let (space, category) = ("held-history".to_string(), "general".to_string());
        Path((version.clone(), space, category, "held".to_string()))
    };

    let query = Query(HistoryQuery { limit: None });
    let request = get_history(State(state.clone()), Extension(user.clone()), post(), query);
    let entries = assert_opens_off_runtime(&config, request).await.unwrap();
    assert!(entries.0.iter().any(|entry| entry.full_id == version));
    let request = get_version(State(state.clone()), Extension(user.clone()), at());
    let content = assert_opens_off_runtime(&config, request).await.unwrap();
    assert_eq!(content.0.id, version);
    let request = get_diff(State(state), Extension(user), at());
    let _diff = assert_opens_off_runtime(&config, request).await.unwrap();
}

#[tokio::test]
async fn status_reads_the_site_repository_off_the_runtime_thread() {
    let (tmp, state, user, _, _) = mirrored_post("held-status").await;
    sakka_git::configure_remote(tmp.path(), "https://example.invalid/held.git").unwrap();
    let request = get_status(State(state), Extension(user));
    let status = assert_opens_off_runtime(&tmp.path().join(".git/config"), request)
        .await
        .unwrap();
    assert!(status.0.initialized);
}
