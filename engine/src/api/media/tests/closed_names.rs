//! Deleting a name whose files stayed behind works on the storage they are on.

use crate::api::rbac_http_test::{create_test_user, make_state, post_request};
use crate::serve::AppState;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use sakka_db::media::{self, uploads};
use std::sync::Arc;
use tower::ServiceExt;

const NAME: &str = "clip.mov";

struct Setup {
    _tmp: tempfile::TempDir,
    state: Arc<AppState>,
    cleaner: i64,
    session: String,
}

impl Setup {
    /// `clip.mov` on the default storage and on `archive`, in no library row.
    async fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state(tmp.path()).await;
        Arc::get_mut(&mut state)
            .expect("state not shared yet")
            .media_backends
            .insert(
                "archive".into(),
                Arc::new(sakka_media::local::LocalBackend::new(
                    &tmp.path().join("archive"),
                )),
            );
        for backend in ["local", "archive"] {
            let storage = state.backend(backend).unwrap();
            storage
                .upload(NAME, backend.as_bytes(), "video/quicktime")
                .await
                .unwrap();
        }
        let (cleaner, session) =
            create_test_user(&state.pool, "cleaner", sakka_db::users::Role::Admin).await;
        Self {
            _tmp: tmp,
            state,
            cleaner,
            session,
        }
    }

    /// Close the name as an operation on `backend` does when it cannot delete
    /// the files it leaves.
    async fn close(&self, backend: &str) {
        let pool = &self.state.pool;
        let row = media::MediaRow {
            filename: NAME.into(),
            content_type: "video/quicktime".into(),
            size: 1,
            sha256: "sha-clip".into(),
            uploaded_at: 1,
            uploaded_by: Some(self.cleaner),
            backend: backend.into(),
            is_private: false,
            probe_json: None,
        };
        media::upsert(pool, &row).await.unwrap();
        let claim = uploads::acquire(pool, &[NAME.to_owned()], None, true, false, false)
            .await
            .unwrap()
            .unwrap();
        let mut tx = claim.transaction().await.unwrap();
        media::delete(&mut **tx, NAME).await.unwrap();
        tx.commit().await.unwrap();
        claim.uncertain().await.unwrap();
    }

    async fn delete(&self, bulk: bool) -> (StatusCode, String) {
        let request = if bulk {
            let body = serde_json::json!({"filenames": [NAME]});
            post_request("/admin/media/bulk-delete", Some(&self.session), body)
        } else {
            Request::delete(format!("/media/{NAME}"))
                .header("cookie", format!("sakka_session={}", self.session))
                .body(Body::empty())
                .unwrap()
        };
        let response = crate::api::router(self.state.clone())
            .oneshot(request)
            .await
            .unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, String::from_utf8(body.to_vec()).unwrap())
    }

    /// Whether the default storage and `archive` hold the file.
    async fn stored(&self) -> [bool; 2] {
        let mut stored = [false; 2];
        for (held, backend) in stored.iter_mut().zip(["local", "archive"]) {
            *held = self.state.backend(backend).unwrap().get(NAME).await.is_ok();
        }
        stored
    }

    /// Whether an upload of the file's owner may use the name.
    async fn is_free(&self) -> bool {
        uploads::acquire(
            &self.state.pool,
            &[NAME.to_owned()],
            Some(self.cleaner),
            true,
            false,
            true,
        )
        .await
        .unwrap()
        .is_some()
    }
}

#[tokio::test]
async fn a_delete_removes_the_files_from_their_storage() {
    for bulk in [false, true] {
        let setup = Setup::new().await;
        setup.close("archive").await;
        let (status, body) = setup.delete(bulk).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(setup.stored().await, [true, false]);
        assert!(setup.is_free().await);
    }
}

#[tokio::test]
async fn a_name_without_a_noted_storage_is_deleted_on_the_default_one() {
    for bulk in [false, true] {
        let setup = Setup::new().await;
        setup.close("archive").await;
        sqlx::query("UPDATE media_uploads SET backend = NULL")
            .execute(&setup.state.pool)
            .await
            .unwrap();
        let (status, body) = setup.delete(bulk).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(setup.stored().await, [false, true]);
        assert!(setup.is_free().await);
    }
}

#[tokio::test]
async fn a_delete_names_a_storage_that_was_removed() {
    for bulk in [false, true] {
        let setup = Setup::new().await;
        setup.close("removed").await;
        let (status, body) = setup.delete(bulk).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
        assert!(body.contains("Backend 'removed' not found"), "{body}");
        assert_eq!(setup.stored().await, [true, true]);
        assert!(!setup.is_free().await);
    }
}
