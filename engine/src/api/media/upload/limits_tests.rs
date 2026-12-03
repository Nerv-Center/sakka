use super::limits::{self, DEFAULT_FREE_SPACE_FLOOR_BYTES};
use crate::api::ApiError;
use axum::{body::to_bytes, response::IntoResponse};
use sakka_db::media::upload_limits::{LimitKind, LimitRefusal, UploadLimits};

#[derive(Clone, Copy)]
struct StubBackend {
    free_space: Option<u64>,
    panic_on_free_space: bool,
}

impl StubBackend {
    fn with_free_space(free_space: Option<u64>) -> Self {
        Self {
            free_space,
            panic_on_free_space: false,
        }
    }

    fn panicking() -> Self {
        Self {
            free_space: None,
            panic_on_free_space: true,
        }
    }
}

#[async_trait::async_trait]
impl sakka_media::MediaBackend for StubBackend {
    async fn free_space(&self) -> Option<u64> {
        assert!(!self.panic_on_free_space, "free_space must not be called");
        self.free_space
    }

    async fn upload(
        &self,
        _filename: &str,
        _data: &[u8],
        _content_type: &str,
    ) -> anyhow::Result<sakka_media::MediaEntry> {
        unimplemented!()
    }

    async fn get(&self, _filename: &str) -> anyhow::Result<Vec<u8>> {
        unimplemented!()
    }

    async fn delete(&self, _filename: &str) -> anyhow::Result<()> {
        unimplemented!()
    }

    async fn list(&self) -> anyhow::Result<Vec<sakka_media::MediaEntry>> {
        unimplemented!()
    }

    async fn rename(&self, _from: &str, _to: &str) -> anyhow::Result<sakka_media::MediaEntry> {
        unimplemented!()
    }
}

async fn error_message(error: ApiError) -> String {
    let response = error.into_response();
    let body = to_bytes(response.into_body(), 4096).await.unwrap();
    serde_json::from_slice::<serde_json::Value>(&body).unwrap()["error"]
        .as_str()
        .unwrap()
        .to_string()
}

#[test]
fn format_size_matches_the_web() {
    for (bytes, expected) in [
        (0, "0 B"),
        (1023, "1023 B"),
        (1280, "1.3 KB"),
        (1536, "1.5 KB"),
        (1_048_576, "1.0 MB"),
        (1_288_490_189, "1.2 GB"),
        (2_147_483_648, "2.0 GB"),
    ] {
        assert_eq!(limits::format_size(bytes), expected);
    }
}

#[test]
fn format_size_down_truncates_without_overflow() {
    assert_eq!(limits::format_size_down(2_093_796_557), "1.9 GB");
    assert_eq!(limits::format_size(2_093_796_557), "2.0 GB");
    assert_eq!(limits::format_size_down(2_147_483_648), "2.0 GB");
    assert_eq!(limits::format_size_down(1280), "1.2 KB");
    assert_eq!(limits::format_size_down(1023), "1023 B");
    assert_eq!(limits::format_size_down(u64::MAX), "17179869183.9 GB");
}

#[tokio::test]
async fn limit_errors_read_as_specified() {
    let refusal = LimitRefusal {
        kind: LimitKind::Account,
        used_bytes: 2_093_796_557,
        limit_bytes: 2_147_483_648,
        file_bytes: 125_829_120,
    };
    let file = limits::display_name("space/holiday-video.mp4");
    let error = limits::limit_error(file, &refusal, false);
    assert_eq!(error.status(), axum::http::StatusCode::INSUFFICIENT_STORAGE);
    assert_eq!(
        error_message(error).await,
        "Could not upload holiday-video.mp4: your upload limit is reached, 1.9 GB of 2.0 GB used. This file is 120.0 MB."
    );

    let site_error = limits::limit_error(
        file,
        &LimitRefusal {
            kind: LimitKind::Site,
            ..refusal
        },
        true,
    );
    assert_eq!(
        error_message(site_error).await,
        "Could not upload holiday-video.mp4: the site's upload limit is reached, 1.9 GB of 2.0 GB used. This file is 120.0 MB."
    );

    let site_error_without_totals = limits::limit_error(
        file,
        &LimitRefusal {
            kind: LimitKind::Site,
            ..refusal
        },
        false,
    );
    assert_eq!(
        error_message(site_error_without_totals).await,
        "Could not upload holiday-video.mp4: the site's upload limit is reached."
    );
}

#[tokio::test]
async fn floor_refuses_when_too_little_space_would_remain() {
    let floor = 2 * 1024 * 1024 * 1024;
    let backend = StubBackend::with_free_space(Some(floor + 10));

    let error = limits::check_floor(&backend, "a.png", 20, floor, "upload")
        .await
        .unwrap_err();
    assert_eq!(error.status(), axum::http::StatusCode::INSUFFICIENT_STORAGE);
    assert_eq!(
        error_message(error).await,
        "Could not upload a.png: the server's disk is too full."
    );
    limits::check_floor(&backend, "a.png", 10, floor, "upload")
        .await
        .unwrap();
}

#[tokio::test]
async fn floor_refuses_when_the_local_media_directory_is_missing() {
    let root = tempfile::TempDir::new().unwrap();
    let backend = sakka_media::local::LocalBackend::new(root.path());

    let error = limits::check_floor(&backend, "a.png", 1, u64::MAX, "upload")
        .await
        .unwrap_err();
    assert_eq!(error.status(), axum::http::StatusCode::INSUFFICIENT_STORAGE);
    assert_eq!(
        error_message(error).await,
        "Could not upload a.png: the server's disk is too full."
    );
}

#[tokio::test]
async fn floor_ignores_unreadable_free_space_and_remote_backends() {
    let backend = StubBackend::with_free_space(None);
    limits::check_floor(&backend, "a.png", 20, 2 * 1024 * 1024 * 1024, "upload")
        .await
        .unwrap();

    let backend = StubBackend::panicking();
    limits::check_floor(&backend, "a.png", 20, 0, "upload")
        .await
        .unwrap();
}

#[tokio::test]
async fn limits_read_defaults_when_unset() {
    let pool = sakka_db::test_support::pool().await;
    for key in [
        sakka_db::settings::MEDIA_UPLOAD_SITE_CAP_BYTES,
        sakka_db::settings::MEDIA_UPLOAD_FREE_SPACE_FLOOR_BYTES,
        sakka_db::settings::MEDIA_UPLOAD_DEFAULT_ALLOWANCE_BYTES,
    ] {
        sakka_db::settings::delete(&pool, key).await.unwrap();
    }

    assert_eq!(
        limits::load_limits(&pool).await.unwrap(),
        UploadLimits::default()
    );
    assert_eq!(
        limits::load_floor(&pool).await.unwrap(),
        DEFAULT_FREE_SPACE_FLOOR_BYTES
    );

    sakka_db::settings::set(
        &pool,
        sakka_db::settings::MEDIA_UPLOAD_FREE_SPACE_FLOOR_BYTES,
        "0",
    )
    .await
    .unwrap();
    assert_eq!(limits::load_floor(&pool).await.unwrap(), 0);
}
