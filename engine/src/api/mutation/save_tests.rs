//! HTTP saves must answer while a writer queued behind them holds the project.

use super::endpoint_tests::operator;
use crate::api::rbac_http_test::{patch_request, post_request};
use crate::mutation_store::{WriteGate, gate_observe, recovery};
use crate::serve::AppState;
use anyhow::Context;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use mamori::crawlers::observation::ObservationMode;
use mamori::crawlers::{CrawlerFlags, CrawlerPolicy};
use sakka_db::test_support::HANG_LIMIT;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use tokio::time::timeout;
use tower::ServiceExt;

mod categories;
mod posts;
mod queues;
mod spaces;
mod themes;

async fn next_writer_queued(project: &Path) {
    while gate_observe::counts(project).exclusive_waiting == 0 {
        tokio::task::yield_now().await;
    }
}

async fn saved_with_next_writer(
    state: &Arc<AppState>,
    request: Request<Body>,
) -> (WriteGate, Value) {
    let project = state.project_dir.canonicalize().unwrap();
    let (committed, resume) = crate::api::auth::credential_race_tests::install(
        "filesystem-recovery",
        &project.to_string_lossy(),
    );
    let mut save = tokio::spawn(crate::api::router(state.clone()).oneshot(request));
    let next_writer: anyhow::Result<WriteGate> = async {
        timeout(HANG_LIMIT, committed)
            .await
            .context("the save did not reach filesystem recovery")??;

        let writer = recovery::acquire(&project, &state.pool);
        tokio::pin!(writer);
        tokio::select! {
            _ = &mut writer => anyhow::bail!("the next writer finished before the save resumed"),
            queued = timeout(HANG_LIMIT, next_writer_queued(&project)) => {
                queued.context("the next writer did not queue")?;
            }
        }
        resume
            .send(())
            .map_err(|()| anyhow::anyhow!("the save left filesystem recovery"))?;
        timeout(HANG_LIMIT, writer)
            .await
            .context("the next writer did not acquire the project gate")?
            .map_err(|error| anyhow::anyhow!("the next writer failed with {}", error.status()))
    }
    .await;

    let response = match next_writer {
        Ok(next) => timeout(HANG_LIMIT, &mut save)
            .await
            .context("the committed save waited behind the next writer")
            .map(|response| (next, response)),
        Err(error) => Err(error),
    };
    let (next, response) = match response {
        Ok(result) => result,
        Err(error) => {
            // The pause and the next writer's guard have been released. Give
            // the request time to finish before the test removes its project.
            if timeout(HANG_LIMIT, &mut save).await.is_err() {
                save.abort();
                let _ = save.await;
            }
            panic!("{error:#}");
        }
    };
    let response = response.unwrap().unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = timeout(HANG_LIMIT, to_bytes(response.into_body(), 1024 * 1024))
        .await
        .expect("the response body waited behind the next writer")
        .unwrap();
    (next, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn imported_settings_answer_under_contention() {
    let (_tmp, state, _, session) = operator().await;
    let request = post_request(
        "/admin/settings/import",
        Some(&session),
        json!({"version": 2, "settings": {"site.title": "Imported"}}),
    );
    let (_next, body) = saved_with_next_writer(&state, request).await;

    assert_eq!(body["imported"], 1);
    assert_eq!(body["skipped_secrets"], 0);
    assert_eq!(
        sakka_db::settings::get_all(&state.pool).await.unwrap()["site.title"],
        "Imported"
    );
}

#[tokio::test]
async fn rejected_import_leaves_runtime_and_build_unchanged() {
    let (tmp, state, _, session) = operator().await;
    let config = tmp.path().join("sakka.toml");
    let before_file = std::fs::read(&config).unwrap();
    let before_settings = sakka_db::settings::get_all(&state.pool).await.unwrap();
    let before_policy = serde_json::to_value(state.crawler_cache.read().await.flags).unwrap();
    let before_mode = state.collection_observer.config().mode;
    let builds = state.build_queue.requested();
    crate::mutation_store::test_support::fail_file_commits(&state.pool).await;

    let request = post_request(
        "/admin/settings/import",
        Some(&session),
        json!({
            "version": 2,
            "settings": {
                "site.title": "Rejected",
                "crawler.policy": "lockdown",
                "crawler.observation_mode": "off",
            },
            "infra": {"base_url": "https://rejected.example"},
        }),
    );
    let response = timeout(
        HANG_LIMIT,
        crate::api::router(state.clone()).oneshot(request),
    )
    .await
    .expect("the failed settings import did not finish recovery")
    .unwrap();
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        sakka_db::settings::get_all(&state.pool).await.unwrap(),
        before_settings
    );
    assert_eq!(std::fs::read(config).unwrap(), before_file);
    assert_eq!(
        serde_json::to_value(state.crawler_cache.read().await.flags).unwrap(),
        before_policy,
    );
    assert_eq!(state.collection_observer.config().mode, before_mode);
    assert_eq!(state.build_queue.requested(), builds);
    assert_eq!(
        crate::mutation_store::test_support::pending_journals(tmp.path()),
        0
    );
}

#[tokio::test]
async fn later_settings_patch_wins_after_import() {
    for version in [1, 2] {
        let (_tmp, state, _, session) = operator().await;
        let project = state.project_dir.canonicalize().unwrap();
        let (committed, resume) = crate::api::auth::credential_race_tests::install(
            "filesystem-recovery",
            &project.to_string_lossy(),
        );
        let (refreshed, finish_import) = crate::api::auth::credential_race_tests::install(
            "settings-import-refreshed",
            &state.project_dir.to_string_lossy(),
        );
        let import = post_request(
            "/admin/settings/import",
            Some(&session),
            json!({
                "version": version,
                "settings": {
                    "site.title": "Imported",
                    "crawler.policy": "lockdown",
                    "crawler.observation_mode": "off",
                },
            }),
        );
        let patch = patch_request(
            "/settings/instance",
            Some(&session),
            json!({
                "site.title": "Patched",
                "crawler.policy": "open",
                "crawler.observation_mode": "observe",
            }),
        );
        let router = crate::api::router(state.clone());
        let import = tokio::spawn(router.clone().oneshot(import));
        timeout(HANG_LIMIT, committed).await.unwrap().unwrap();
        let patch = tokio::spawn(router.oneshot(patch));
        let queued = timeout(HANG_LIMIT, next_writer_queued(&project)).await;
        resume.send(()).unwrap();
        timeout(HANG_LIMIT, refreshed)
            .await
            .expect("the import did not publish its crawler settings")
            .unwrap();
        let counts = gate_observe::counts(&project);
        let imported_flags = state.crawler_cache.read().await.flags;
        let imported_mode = state.collection_observer.config().mode;
        finish_import.send(()).unwrap();
        let (import, patch) = timeout(HANG_LIMIT, async { tokio::join!(import, patch) })
            .await
            .expect("the import and queued PATCH did not finish");
        queued.expect("the PATCH did not queue behind the import");
        assert_eq!(
            counts.exclusive_held, 1,
            "v{version} import released its guard before refresh"
        );
        assert_eq!(
            counts.exclusive_waiting, 1,
            "v{version} PATCH overtook the import refresh"
        );
        assert_eq!(
            serde_json::to_value(imported_flags).unwrap(),
            serde_json::to_value(CrawlerFlags::from_policy(CrawlerPolicy::Lockdown)).unwrap(),
        );
        assert_eq!(imported_mode, ObservationMode::Off);
        let import = import.unwrap().unwrap();
        assert_eq!(import.status(), StatusCode::OK, "v{version} import");
        let body = to_bytes(import.into_body(), 4096).await.unwrap();
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["imported"], 3);
        assert_eq!(body["skipped_secrets"], 0);
        assert_eq!(
            patch.unwrap().unwrap().status(),
            StatusCode::OK,
            "v{version} PATCH"
        );
        let stored = sakka_db::settings::get_all(&state.pool).await.unwrap();
        assert_eq!(stored["site.title"], "Patched");
        assert_eq!(stored["crawler.policy"], "open");
        assert_eq!(stored["crawler.observation_mode"], "observe");
        assert_eq!(
            serde_json::to_value(state.crawler_cache.read().await.flags).unwrap(),
            serde_json::to_value(CrawlerFlags::from_policy(CrawlerPolicy::Open)).unwrap(),
        );
        assert_eq!(
            state.collection_observer.config().mode,
            ObservationMode::Observe
        );
    }
}
