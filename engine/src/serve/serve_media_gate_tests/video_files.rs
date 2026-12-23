//! `/media` serves a video's finished encodes and thumbnail to whoever may
//! read the video, and nothing else of a `.variants` folder.

use super::remote_redirect::{Site, assert_redirect};
use super::*;
use crate::api::auth::AuthUser;
use axum::http::header;
use sakka_content::video_paths::video_variant_path;
use sakka_db::test_support::baitai_jobs;
use sakka_media::variants::thumbnail_path;

async fn add_row(site: &Site, name: &str, backend: &str, owner: i64, is_private: bool) {
    let pool = &site.state.pool;
    let row = sakka_db::media::MediaRow {
        filename: name.into(),
        content_type: "video/quicktime".into(),
        size: 1,
        sha256: format!("sha-{name}"),
        uploaded_at: 1,
        uploaded_by: Some(owner),
        backend: backend.into(),
        is_private,
        probe_json: None,
    };
    sakka_db::media::upsert(pool, &row).await.unwrap();
    sakka_db::media::versions::ensure(pool, name).await.unwrap();
}

/// Store a file in `media/` whose bytes are its own name.
async fn store(site: &Site, name: &str) {
    let path = site.state.project_dir.join("media").join(name);
    tokio::fs::create_dir_all(path.parent().unwrap())
        .await
        .unwrap();
    tokio::fs::write(path, name).await.unwrap();
}

/// The three files made from the video `name`: MP4, AV1 and thumbnail.
fn made_from(name: &str) -> [String; 3] {
    [
        video_variant_path(name, "mp4"),
        video_variant_path(name, "av1"),
        thumbnail_path(name),
    ]
}

/// A running encode of `name`.
async fn start_encode(site: &Site, name: &str, backend: &str, av1: bool) -> i64 {
    let pool = &site.state.pool;
    let params = serde_json::json!({ "av1": av1 }).to_string();
    let id = baitai_jobs::enqueue(pool, name, None, backend, "video", 80, Some(&params))
        .await
        .unwrap();
    baitai_jobs::start(pool, id).await.unwrap();
    id
}

async fn finish_encode(site: &Site, name: &str, backend: &str, av1: bool) {
    let id = start_encode(site, name, backend, av1).await;
    baitai_jobs::mark_done(&site.state.pool, id).await.unwrap();
}

/// A local video with a finished encode and a thumbnail.
async fn encoded_video(site: &Site, name: &str, owner: i64, is_private: bool) {
    add_row(site, name, "local", owner, is_private).await;
    store(site, name).await;
    for file in made_from(name) {
        store(site, &file).await;
    }
    finish_encode(site, name, "local", true).await;
}

#[tokio::test]
async fn files_of_a_public_video_are_public() {
    let site = Site::new().await;
    encoded_video(&site, "clip.mov", site.uploader, false).await;
    for (file, content_type) in
        made_from("clip.mov")
            .into_iter()
            .zip(["video/mp4", "video/mp4", "image/jpeg"])
    {
        let (status, headers, body) = site.get(&file, None).await;
        assert_eq!(status, StatusCode::OK, "{file}");
        assert_eq!(body, file.as_bytes());
        assert_eq!(headers[header::CONTENT_TYPE], content_type);
        assert!(!headers.contains_key(header::CACHE_CONTROL));

        let mut answers = Vec::new();
        for name in ["clip.mov", &file] {
            let mut request = site.request("GET", name, None).await;
            request
                .headers_mut()
                .insert(header::RANGE, HeaderValue::from_static("bytes=0-3"));
            answers.push(site.send(request).await.0);
        }
        assert_eq!(answers[0], answers[1], "a range of {file}");
    }
}

#[tokio::test]
async fn files_of_a_private_video_need_the_right_to_read_it() {
    let site = Site::new().await;
    encoded_video(&site, "vault/film.mp4", site.uploader, false).await;
    encoded_video(&site, "own.mp4", site.uploader, true).await;
    let missing = site.get("missing.png", None).await;
    for (video, reader, refused) in [
        (
            "vault/film.mp4",
            site.member,
            [None, Some(site.outsider), Some(site.uploader)],
        ),
        (
            "own.mp4",
            site.uploader,
            [None, Some(site.outsider), Some(site.member)],
        ),
    ] {
        for file in made_from(video) {
            let (status, headers, body) = site.get(&file, Some(reader)).await;
            assert_eq!(status, StatusCode::OK, "{file}");
            assert_eq!(body, file.as_bytes());
            assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
            for user in refused {
                assert_eq!(site.get(&file, user).await, missing, "{file} for {user:?}");
            }
        }
    }
}

#[tokio::test]
async fn other_files_of_a_hidden_folder_stay_refused() {
    let site = Site::new().await;
    let missing = site.get("missing.png", None).await;
    encoded_video(&site, "clip.mov", site.uploader, false).await;
    // Its encode made no AV1 file.
    encoded_video(&site, "plain.mov", site.uploader, false).await;
    finish_encode(&site, "plain.mov", "local", false).await;
    for name in ["running.mov", "failed.mov", "photo.png"] {
        add_row(&site, name, "local", site.uploader, false).await;
    }
    start_encode(&site, "running.mov", "local", true).await;
    let failed = start_encode(&site, "failed.mov", "local", true).await;
    baitai_jobs::mark_failed(&site.state.pool, failed, "encoder error", 1)
        .await
        .unwrap();

    for name in [
        ".manifest.json",
        ".variants/.manifest.json",
        ".variants/notes.txt",
        ".variants/photo.png.webp",
        ".variants/photo.png.thumb.jpg",
        ".variants/clip.mov.encode-7.mp4",
        ".variants/.variants/clip.mov.mp4",
        ".variants/plain.mov.av1.mp4",
        ".variants/running.mov.mp4",
        ".variants/running.mov.av1.mp4",
        ".variants/failed.mov.mp4",
        ".variants/failed.mov.av1.mp4",
        // No such video in the library.
        ".variants/orphan.mov.mp4",
        ".variants/orphan.mov.av1.mp4",
        ".variants/orphan.mov.thumb.jpg",
        "vault/.variants/orphan.mov.mp4",
    ] {
        store(&site, name).await;
        assert_eq!(site.get(name, None).await, missing, "{name}");
    }
    // Windows finds the file of `clip.mov` by this name.
    let alias = ".variants/CLIP.mov.mp4";
    assert_eq!(site.get(alias, None).await, missing);
}

#[cfg(unix)]
#[tokio::test]
async fn a_link_in_place_of_an_encode_is_refused() {
    let site = Site::new().await;
    let missing = site.get("missing.png", None).await;
    encoded_video(&site, "clip.mov", site.uploader, false).await;
    store(&site, ".manifest.json").await;
    let media = site.state.project_dir.join("media");
    let encode = media.join(".variants/clip.mov.mp4");
    std::fs::remove_file(&encode).unwrap();
    std::os::unix::fs::symlink(media.join(".manifest.json"), &encode).unwrap();
    assert_eq!(site.get(".variants/clip.mov.mp4", None).await, missing);
}

#[tokio::test]
async fn files_on_a_remote_storage_redirect_like_their_video() {
    let site = Site::new().await;
    let missing = site.get("missing.png", None).await;
    add_row(&site, "my clip.mov", "cold", site.uploader, false).await;
    let encode = ".variants/my%20clip.mov.mp4";
    assert_eq!(site.get(encode, None).await, missing);

    finish_encode(&site, "my clip.mov", "cold", true).await;
    for file in made_from("my clip.mov") {
        let file = file.replace(' ', "%20");
        let location = format!("https://cdn.example/files/{file}");
        assert_redirect(&site.get(&file, None).await, &location, None);
    }

    // `Site` has a row for this one.
    let pool = &site.state.pool;
    sakka_db::media::versions::ensure(pool, "vault/clip.mp4")
        .await
        .unwrap();
    finish_encode(&site, "vault/clip.mp4", "cold", true).await;
    for file in made_from("vault/clip.mp4") {
        let location = format!("https://signed.example/{file}?expires=3600");
        assert_redirect(
            &site.get(&file, Some(site.member)).await,
            &location,
            Some("private, no-store"),
        );
        for user in [None, Some(site.outsider)] {
            assert_eq!(site.get(&file, user).await, missing, "{file} for {user:?}");
        }
    }
}

#[tokio::test]
async fn a_repeated_encode_replaces_the_files_when_it_is_done() {
    let site = Site::new().await;
    encoded_video(&site, "clip.mov", site.uploader, false).await;
    let [mp4, av1, _] = made_from("clip.mov");
    let repeated = start_encode(&site, "clip.mov", "local", false).await;
    for file in [&mp4, &av1] {
        assert_eq!(site.get(file, None).await.0, StatusCode::OK, "{file}");
    }
    baitai_jobs::mark_done(&site.state.pool, repeated)
        .await
        .unwrap();
    assert_eq!(site.get(&mp4, None).await.0, StatusCode::OK);
    assert_eq!(site.get(&av1, None).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn files_follow_a_video_that_is_hidden_moved_or_deleted() {
    use crate::api::media;
    use axum::extract::{Path, State};

    let site = Site::new().await;
    let pool = &site.state.pool;
    let id = sakka_db::users::create(pool, "operator", "*", sakka_db::users::Role::Admin)
        .await
        .unwrap();
    let user = || {
        axum::Extension(AuthUser {
            id,
            username: "operator".into(),
            role: "admin".into(),
        })
    };
    let media_dir = site.state.project_dir.join("media");
    for video in ["hidden.mov", "moved.mov", "deleted.mov"] {
        encoded_video(&site, video, id, false).await;
        for file in made_from(video) {
            assert_eq!(site.get(&file, None).await.0, StatusCode::OK, "{file}");
        }
    }

    let _ = media::set_visibility(
        State(site.state.clone()),
        user(),
        media::test_session_headers(pool, id).await,
        Path("hidden.mov".to_owned()),
        axum::Json(media::SetVisibilityRequest { is_private: true }),
    )
    .await
    .unwrap();
    let [mp4, av1, thumbnail] = made_from("hidden.mov");
    for file in [&mp4, &av1, &thumbnail] {
        assert_eq!(site.get(file, None).await.0, StatusCode::NOT_FOUND);
    }
    // The change ended the encode, as it does for pages.
    for file in [&mp4, &av1] {
        assert_eq!(site.get(file, Some(id)).await.0, StatusCode::NOT_FOUND);
    }
    assert_eq!(site.get(&thumbnail, Some(id)).await.0, StatusCode::OK);
    finish_encode(&site, "hidden.mov", "local", true).await;
    assert_eq!(site.get(&mp4, Some(id)).await.0, StatusCode::OK);
    assert_eq!(site.get(&mp4, None).await.0, StatusCode::NOT_FOUND);

    let _ = media::move_file(
        State(site.state.clone()),
        user(),
        media::test_session_headers(pool, id).await,
        axum::Json(media::move_ops::MoveMediaRequest {
            from: "moved.mov".into(),
            to: "arrived.mov".into(),
        }),
    )
    .await
    .unwrap();
    let _ = media::delete(
        State(site.state.clone()),
        user(),
        media::test_session_headers(pool, id).await,
        Path("deleted.mov".to_owned()),
    )
    .await
    .unwrap();
    assert_eq!(site.get("arrived.mov", None).await.0, StatusCode::OK);
    for video in ["moved.mov", "arrived.mov", "deleted.mov"] {
        for file in made_from(video) {
            assert_eq!(site.get(&file, None).await.0, StatusCode::NOT_FOUND);
            assert!(!media_dir.join(&file).exists(), "{file}");
        }
    }
}
