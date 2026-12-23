//! A picture that an earlier file of a name left behind is not served for the
//! next one.

use super::*;
use axum::body::{Body, to_bytes};
use axum::http::header;
use sakka_db::media::{find, uploads};
use sakka_db::test_support::HANG_LIMIT;
use sakka_media::variants::{image_variant_paths, thumbnail_path};
use tower::ServiceExt;

struct Site {
    project: TempDir,
    state: Arc<AppState>,
    owner: i64,
}

impl Site {
    /// A site where the owner deleted an earlier file called `name`, which may
    /// have left versions.
    async fn new(name: &str) -> Self {
        let project = TempDir::new().unwrap();
        std::fs::write(
            project.path().join("sakka.toml"),
            "title = 'Pictures'\nbase_url = ''\n",
        )
        .unwrap();
        let pool = sakka_db::test_support::pool().await;
        let state = Arc::new(test_app_state(project.path(), pool.clone()).await);
        let owner = sakka_db::users::create(&pool, "owner", "unused", sakka_db::users::Role::Admin)
            .await
            .unwrap();
        let floor = sakka_db::settings::MEDIA_UPLOAD_FREE_SPACE_FLOOR_BYTES;
        sakka_db::settings::set(&pool, floor, "0").await.unwrap();
        sqlx::query(
            "INSERT INTO media_uploads
             (filename, token, uploaded_by, pending, verified, retain_authority)
             VALUES ($1, 'earlier', $2, FALSE, TRUE, TRUE)",
        )
        .bind(name)
        .bind(owner)
        .execute(&pool)
        .await
        .unwrap();
        Self {
            project,
            state,
            owner,
        }
    }

    async fn leave(&self, version: &str) {
        self.state
            .default_media_backend()
            .upload(version, b"old picture", "image/webp")
            .await
            .unwrap();
    }

    /// Upload a file and wait until the work after the answer is done.
    async fn upload(&self, name: &str, mime: &str, data: &[u8]) {
        let mut body = format!(
            "--part\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n\
             Content-Type: {mime}\r\n\r\n"
        )
        .into_bytes();
        body.extend_from_slice(data);
        body.extend_from_slice(b"\r\n--part--\r\n");
        let mut upload = authed_request(&self.state, self.owner).await;
        *upload.method_mut() = axum::http::Method::POST;
        *upload.uri_mut() = "/media".parse().unwrap();
        upload.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("multipart/form-data; boundary=part"),
        );
        *upload.body_mut() = Body::from(body);
        let answer = crate::api::router(self.state.clone())
            .oneshot(upload)
            .await
            .unwrap();
        assert_eq!(answer.status(), StatusCode::OK, "{name}");
        let pending = "SELECT pending FROM media_uploads WHERE filename = $1";
        tokio::time::timeout(HANG_LIMIT, async {
            while sqlx::query_scalar::<_, bool>(pending)
                .bind(name)
                .fetch_one(&self.state.pool)
                .await
                .unwrap()
            {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the upload ends");
    }

    /// Read `path` as the owner, who accepts every version of a picture.
    async fn read(&self, path: &str) -> (StatusCode, String, Vec<u8>) {
        let mut read = authed_request(&self.state, self.owner).await;
        *read.uri_mut() = format!("/media/{path}").parse().unwrap();
        read.headers_mut().insert(
            header::ACCEPT,
            HeaderValue::from_static("image/avif,image/webp,image/jxl"),
        );
        let answer = axum::Router::new()
            .route("/media/{*path}", axum::routing::get(serve_media))
            .with_state(self.state.clone())
            .oneshot(read)
            .await
            .unwrap();
        let status = answer.status();
        let mime = answer
            .headers()
            .get(header::CONTENT_TYPE)
            .map(|mime| mime.to_str().unwrap().to_owned())
            .unwrap_or_default();
        let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
        (status, mime, body.to_vec())
    }
}

fn picture() -> Vec<u8> {
    crate::compiler_process::tests::support::test_png(256, 256)
}

#[tokio::test]
async fn a_new_file_is_served_with_its_own_version() {
    let site = Site::new("photo.png").await;
    let versions = image_variant_paths("photo.png");
    for version in versions.all() {
        site.leave(version).await;
    }
    site.upload("photo.png", "image/png", &picture()).await;
    let (status, mime, body) = site.read("photo.png").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(mime, "image/webp");
    assert!(body.starts_with(b"RIFF"), "the old picture is served");
}

#[tokio::test]
async fn an_old_thumbnail_is_not_served_for_a_video_without_one() {
    let site = Site::new("clip.mov").await;
    let thumbnail = thumbnail_path("clip.mov");
    site.leave(&thumbnail).await;
    let video = b"\0\0\0\x14ftypqt  no pictures";
    site.upload("clip.mov", "video/quicktime", video).await;
    assert_eq!(site.read("clip.mov").await.2, video);
    assert_eq!(site.read(&thumbnail).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn an_old_version_is_not_served_when_no_version_is_made() {
    let site = Site::new("photo.png").await;
    let pool = &site.state.pool;
    let webp = sakka_db::settings::MEDIA_CONVERT_WEBP;
    sakka_db::settings::set(pool, webp, "false").await.unwrap();
    site.leave(&image_variant_paths("photo.png").avif).await;
    site.upload("photo.png", "image/png", &picture()).await;
    let (status, mime, _) = site.read("photo.png").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(mime, "image/png");
}

#[tokio::test]
async fn an_old_version_that_cannot_be_deleted_leaves_the_new_file_readable() {
    let site = Site::new("photo.png").await;
    // A folder in place of the version, which no deletion removes.
    let version = image_variant_paths("photo.png").avif;
    let folder = site.project.path().join("media").join(version);
    std::fs::create_dir_all(folder.join("inside")).unwrap();
    site.upload("photo.png", "image/png", &picture()).await;
    assert_eq!(site.read("photo.png").await.0, StatusCode::OK);

    let pool = &site.state.pool;
    assert!(find(pool, "photo.png").await.unwrap().unwrap().is_private);
    let names = ["photo.png".to_owned()];
    let claim = uploads::acquire(pool, &names, None, true, false, false)
        .await
        .unwrap()
        .expect("the name is free");
    assert!(claim.fully_retained());
    claim.finish_unchanged().await.unwrap();
}
