//! A storage barrier exposes the serialization point before an audited delivery.
use super::*;
use sakka_media::{MediaBackend, MediaEntry};
use tokio::sync::Notify;

struct PausedBackend {
    inner: Arc<dyn MediaBackend>,
    started: Notify,
    release: Notify,
}

#[async_trait::async_trait]
impl MediaBackend for PausedBackend {
    fn local_directory(&self) -> Option<&std::path::Path> {
        self.inner.local_directory()
    }
    async fn upload(&self, filename: &str, bytes: &[u8], mime: &str) -> anyhow::Result<MediaEntry> {
        self.inner.upload(filename, bytes, mime).await
    }
    async fn get(&self, filename: &str) -> anyhow::Result<Vec<u8>> {
        self.started.notify_one();
        self.release.notified().await;
        self.inner.get(filename).await
    }
    async fn delete(&self, filename: &str) -> anyhow::Result<()> {
        self.inner.delete(filename).await
    }
    async fn list(&self) -> anyhow::Result<Vec<MediaEntry>> {
        self.inner.list().await
    }
    async fn rename(&self, from: &str, to: &str) -> anyhow::Result<MediaEntry> {
        self.inner.rename(from, to).await
    }
}

async fn paused_fixture() -> (Fixture, Arc<PausedBackend>, String) {
    let mut f = Fixture::new().await;
    media::seed(&f, "vault/file.txt", b"exact original", "text/plain").await;
    let paused = Arc::new(PausedBackend {
        inner: f.state.backend("local").unwrap().clone(),
        started: Notify::new(),
        release: Notify::new(),
    });
    Arc::get_mut(&mut f.state)
        .unwrap()
        .media_backends
        .insert("local".into(), paused.clone());
    let grant = f.grant("/media/vault/file.txt").await;
    (f, paused, grant["id"].as_str().unwrap().to_owned())
}

fn start_read(f: &Fixture, id: &str) -> tokio::task::JoinHandle<axum::response::Response> {
    let app = crate::api::router(f.state.clone());
    let request = Request::builder()
        .uri(format!("/admin/investigations/{id}/content"))
        .header("cookie", format!("sakka_session={}", f.token))
        .body(Body::empty())
        .unwrap();
    tokio::spawn(async move { app.oneshot(request).await.unwrap() })
}

#[tokio::test]
async fn revoke_before_the_audit_commit_wins_over_a_slow_original_read() {
    let (f, paused, id) = paused_fixture().await;
    let read = start_read(&f, &id);
    tokio::time::timeout(
        sakka_db::test_support::HANG_LIMIT,
        paused.started.notified(),
    )
    .await
    .unwrap();
    let (status, _, _) = tokio::time::timeout(
        sakka_db::test_support::HANG_LIMIT,
        f.send(
            Some(&f.token),
            "POST",
            &format!("/admin/investigations/{id}/end"),
            serde_json::json!({}),
        ),
    )
    .await
    .unwrap();
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "slow storage must not hold the publication lock"
    );
    paused.release.notify_one();
    let response = read.await.unwrap();
    assert_eq!(response.status(), StatusCode::GONE);
    let bytes = to_bytes(response.into_body(), 2048).await.unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("exact original"));
    let views = sakka_db::investigations::view_counts(&f.state.pool, std::slice::from_ref(&id))
        .await
        .unwrap();
    assert!(!views.contains_key(&id));
}

#[tokio::test]
async fn a_view_claim_fences_updates_and_the_following_update_ends_access() {
    let (f, paused, id) = paused_fixture().await;
    let read = start_read(&f, &id);
    tokio::time::timeout(
        sakka_db::test_support::HANG_LIMIT,
        paused.started.notified(),
    )
    .await
    .unwrap();
    let status = f
        .send(
            Some(&f.member),
            "PUT",
            "/media-visibility/vault/file.txt",
            serde_json::json!({"is_private":false}),
        )
        .await
        .0;
    assert_eq!(status, StatusCode::CONFLICT);
    paused.release.notify_one();
    let response = read.await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        to_bytes(response.into_body(), 2048).await.unwrap().as_ref(),
        b"exact original"
    );
    assert_eq!(
        f.send(
            Some(&f.member),
            "PUT",
            "/media-visibility/vault/file.txt",
            serde_json::json!({"is_private":false})
        )
        .await
        .0,
        StatusCode::OK
    );
    let row = sakka_db::investigations::get(&f.state.pool, &id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.end_reason.as_deref(), Some("changed"));
    assert_eq!(
        sakka_db::investigations::view_counts(&f.state.pool, std::slice::from_ref(&id))
            .await
            .unwrap()[&id],
        1
    );
}

#[tokio::test]
async fn a_read_whose_request_ends_leaves_the_file_as_it_was() {
    let (f, paused, id) = paused_fixture().await;
    let read = start_read(&f, &id);
    tokio::time::timeout(
        sakka_db::test_support::HANG_LIMIT,
        paused.started.notified(),
    )
    .await
    .unwrap();
    read.abort();
    assert!(read.await.unwrap_err().is_cancelled());

    // The claim of the read ends in a task of its own.
    let pool = &f.state.pool;
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
        while sqlx::query_scalar::<_, bool>("SELECT pending FROM media_uploads WHERE filename = $1")
            .bind("vault/file.txt")
            .fetch_optional(pool)
            .await
            .unwrap()
            == Some(true)
        {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the claim ends");
    let blocked = sakka_db::media::uploads::read_blocked(pool, "vault/file.txt")
        .await
        .unwrap();
    assert!(!blocked);
    paused.release.notify_one();
    let response = start_read(&f, &id).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}
