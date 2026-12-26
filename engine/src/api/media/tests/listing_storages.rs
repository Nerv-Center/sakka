//! `GET /api/media` lists files on every storage, not only the default one.

use super::*;
use sakka_media::MediaBackend;
use sakka_media::local::LocalBackend;

const S3_DEFAULT: &str = "\
title = 'Test'
base_url = 'http://localhost'
[media.backends.archive]
type = 's3'
public_url = 'https://cdn.example'
[media.backends.disk]
type = 'local'
";

/// A site whose default storage is the S3 storage `archive`, with the local
/// storage `disk` beside it. A folder of its own stands in for the bucket.
async fn s3_default_state(project: &std::path::Path) -> AppState {
    std::fs::write(project.join("sakka.toml"), S3_DEFAULT).unwrap();
    let pool = sakka_db::test_support::pool().await;
    let mut state = crate::serve::test_app_state(project, pool).await;
    state.media_backends = [
        ("archive", LocalBackend::new(&project.join("bucket"))),
        ("disk", LocalBackend::new(project)),
    ]
    .into_iter()
    .map(|(name, storage)| (name.to_owned(), Arc::new(storage) as Arc<dyn MediaBackend>))
    .collect();
    state.local_media_backends = ["disk".to_owned()].into();
    state.default_backend = "archive".into();
    state
}

async fn add_space(state: &AppState, slug: &str, visibility: &str) {
    sakka_db::spaces::insert(&state.pool, &space_row(slug, visibility))
        .await
        .unwrap();
}

async fn add_row(
    state: &AppState,
    filename: &str,
    backend: &str,
    is_private: bool,
    uploaded_by: Option<i64>,
    uploaded_at: i64,
) {
    let row = sakka_db::media::MediaRow {
        filename: filename.into(),
        content_type: "image/png".into(),
        size: 7,
        sha256: format!("sha-{filename}"),
        uploaded_at,
        uploaded_by,
        backend: backend.into(),
        is_private,
        probe_json: None,
    };
    sakka_db::media::upsert(&state.pool, &row).await.unwrap();
}

async fn account(
    state: &AppState,
    name: &str,
    role: sakka_db::users::Role,
    writes: Option<&str>,
) -> AuthUser {
    let id = sakka_db::users::create(&state.pool, name, "hash", role)
        .await
        .unwrap();
    if let Some(space) = writes {
        sakka_db::permissions::set(&state.pool, id, space, "author")
            .await
            .unwrap();
    }
    AuthUser {
        id,
        username: name.into(),
        role: role.as_str().into(),
    }
}

async fn listed(state: &Arc<AppState>, user: &AuthUser) -> Vec<MediaEntry> {
    list(State(state.clone()), Extension(user.clone()))
        .await
        .unwrap()
        .0
}

fn names(entries: &[MediaEntry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.name.as_str()).collect()
}

#[tokio::test]
async fn local_files_beside_an_s3_default_are_listed_to_those_who_may_see_them() {
    use sakka_db::users::Role;

    let project = tempfile::tempdir().unwrap();
    let state = Arc::new(s3_default_state(project.path()).await);
    add_space(&state, "news", "public").await;
    add_space(&state, "vault", "private").await;
    let plain = account(&state, "plain", Role::User, None).await;
    let news_writer = account(&state, "news-writer", Role::User, Some("news")).await;
    let vault_writer = account(&state, "vault-writer", Role::User, Some("vault")).await;
    let admin = account(&state, "admin", Role::Admin, None).await;

    let bucket = project.path().join("bucket/media");
    std::fs::create_dir_all(bucket.join("news")).unwrap();
    std::fs::write(bucket.join("news/cover.png"), b"cover").unwrap();
    std::fs::write(bucket.join("without-row.png"), b"old").unwrap();
    add_row(&state, "news/cover.png", "archive", false, None, 1).await;

    add_row(&state, "news/open.png", "disk", false, None, 2).await;
    add_row(&state, "news/draft.png", "disk", true, None, 3).await;
    add_row(&state, "vault/secret.png", "disk", true, None, 4).await;
    // The flag is off, but the space itself is private.
    add_row(&state, "vault/unmarked.png", "disk", false, None, 5).await;
    add_row(&state, "own.png", "disk", true, Some(news_writer.id), 6).await;
    add_row(&state, "removed-space/left.png", "disk", false, None, 7).await;

    let public = ["news/cover.png", "news/open.png", "without-row.png"];
    assert_eq!(names(&listed(&state, &plain).await), public);
    assert_eq!(names(&listed(&state, &admin).await), public);
    assert_eq!(
        names(&listed(&state, &news_writer).await),
        [
            "news/cover.png",
            "news/draft.png",
            "news/open.png",
            "own.png",
            "without-row.png"
        ]
    );
    let vault = listed(&state, &vault_writer).await;
    assert_eq!(
        names(&vault),
        [
            "news/cover.png",
            "news/open.png",
            "vault/secret.png",
            "vault/unmarked.png",
            "without-row.png"
        ]
    );
    assert_eq!(vault[2].url, "/media/vault/secret.png");
    assert_eq!(vault[2].size, 7);
}

#[cfg(feature = "s3")]
#[tokio::test]
async fn s3_files_beside_a_local_default_carry_the_address_the_caller_may_use() {
    use sakka_db::users::Role;

    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("sakka.toml"),
        "title = 'Test'\nbase_url = 'http://localhost'\n\
         [media.backends.local]\ntype = 'local'\n\
         [media.backends.remote]\ntype = 's3'\npublic_url = 'https://cdn.example'\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let mut state = crate::serve::test_app_state(project.path(), pool).await;
    let remote = sakka_content::config::BackendConfig {
        backend_type: "s3".into(),
        endpoint: Some("https://s3.example.com".into()),
        bucket: Some("test-bucket".into()),
        region: Some("us-west-2".into()),
        access_key: Some("AKIATEST".into()),
        secret_key: Some("secrettest".into()),
        public_url: Some("https://cdn.example".into()),
        path_style: false,
    };
    state.media_backends.insert(
        "remote".into(),
        Arc::new(sakka_media::s3::S3Backend::from_backend_config(&remote, "remote").unwrap()),
    );
    let state = Arc::new(state);
    add_space(&state, "news", "public").await;
    let plain = account(&state, "plain", Role::User, None).await;
    let writer = account(&state, "writer", Role::User, Some("news")).await;

    // A copy left on the default storage does not list the file twice.
    let folder = project.path().join("media/news");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("open.png"), b"copy").unwrap();
    add_row(&state, "news/open.png", "remote", false, None, 1).await;
    add_row(&state, "news/secret.png", "remote", true, None, 2).await;

    let seen = listed(&state, &plain).await;
    assert_eq!(names(&seen), ["news/open.png"]);
    assert_eq!(seen[0].url, "https://cdn.example/news/open.png");

    let seen = listed(&state, &writer).await;
    assert_eq!(names(&seen), ["news/open.png", "news/secret.png"]);
    assert!(
        seen[1].url.contains("X-Amz-Signature="),
        "a private S3 file needs a signed address, got: {}",
        seen[1].url
    );
}

#[tokio::test]
async fn unfinished_uploads_on_another_storage_stay_out_of_the_list() {
    let project = tempfile::tempdir().unwrap();
    let state = Arc::new(s3_default_state(project.path()).await);
    let user = account(&state, "plain", sakka_db::users::Role::User, None).await;
    add_row(&state, "done.png", "disk", false, None, 1).await;
    add_row(&state, "unfinished.png", "disk", false, None, 2).await;
    sqlx::query(sakka_db::sq(
        "INSERT INTO media_uploads (filename, token, uploaded_by, pending, verified)
         VALUES ('unfinished.png', 'token', NULL, FALSE, FALSE)",
    ))
    .execute(&state.pool)
    .await
    .unwrap();

    assert_eq!(names(&listed(&state, &user).await), ["done.png"]);
}

#[tokio::test]
async fn another_storage_adds_its_newest_visible_files_up_to_the_limit() {
    let project = tempfile::tempdir().unwrap();
    let state = Arc::new(s3_default_state(project.path()).await);
    let user = account(&state, "plain", sakka_db::users::Role::User, None).await;
    let limit = 500;
    for index in 0..=limit {
        add_row(
            &state,
            &format!("file-{index:03}.png"),
            "disk",
            false,
            None,
            index,
        )
        .await;
    }
    // A newer file the caller may not see takes no place in the list.
    add_row(&state, "hidden.png", "disk", true, None, limit + 1).await;

    let entries = listed(&state, &user).await;
    let seen = names(&entries);
    assert_eq!(seen.len(), 500);
    assert_eq!(seen.first(), Some(&"file-001.png"));
    assert_eq!(seen.last(), Some(&"file-500.png"));
}
