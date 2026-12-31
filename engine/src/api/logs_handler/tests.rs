mod failure;
#[cfg(feature = "serve")]
mod hub;
mod merge;
mod paging;
mod params;
mod token;
mod visibility;

use std::sync::Arc;

use crate::api::rbac_http_test::{create_test_user, get_request, make_state, seed_space};
use crate::serve::AppState;
use axum::{Router, body::to_bytes, http::StatusCode};
use sakka_db::test_support::logs::{self, AuditSeed};
use sakka_db::users::Role;
use serde_json::Value;
use tempfile::TempDir;
use tower::ServiceExt;

struct Fixture {
    tmp: TempDir,
    state: Arc<AppState>,
    app: Router,
    admin: (i64, String),
}

async fn setup() -> Fixture {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let admin = create_test_user(&state.pool, "logs-admin", Role::Admin).await;
    let app = crate::api::router(state.clone());
    Fixture {
        tmp,
        state,
        app,
        admin,
    }
}

async fn get(app: &Router, token: &str, query: &str) -> (StatusCode, Value) {
    let req = get_request(&format!("/admin/logs?{query}"), Some(token));
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = to_bytes(res.into_body(), 4 * 1024 * 1024).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| panic!("{status}: {}", String::from_utf8_lossy(&bytes))),
    )
}

impl Fixture {
    async fn ok(&self, query: &str) -> Value {
        let (status, body) = get(&self.app, &self.admin.1, query).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    }

    async fn audit(&self, at: i64) -> i64 {
        logs::audit_row(
            &self.state.pool,
            AuditSeed {
                action: "mk-77.update",
                created_at: at,
                ip_addr: Some("198.51.100.9"),
                ..Default::default()
            },
        )
        .await
    }

    async fn all_sources(&self, t: i64) {
        self.audit(t).await;
        logs::firewall_row(
            &self.state.firewall_pool,
            "192.0.2.1",
            "tor",
            "mk-77-50%",
            Some("NZ"),
            t * 1_000_000,
        )
        .await;
        logs::honeypot_row(&self.state.pool, "192.0.2.2", "MK-77-Agent", t).await;
        visible_encode_job(self, "blog/mk-77.png", "failed", t - 10, Some(t)).await;
    }
}

async fn visible_encode_job(
    f: &Fixture,
    filename: &str,
    status: &str,
    created_at: i64,
    completed_at: Option<i64>,
) -> i64 {
    let pool = &f.state.pool;
    if let Some(space) = sakka_media::scoped_prefix(filename)
        && sakka_db::spaces::get(pool, space).await.unwrap().is_none()
    {
        seed_space(pool, f.tmp.path(), space, "public").await;
    }
    sakka_db::media::upsert(
        pool,
        &sakka_db::media::MediaRow {
            filename: filename.to_owned(),
            content_type: "image/png".into(),
            size: 42,
            sha256: "test".into(),
            uploaded_at: created_at,
            uploaded_by: None,
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    logs::encode_job(
        pool,
        filename,
        "avif",
        status,
        created_at,
        completed_at,
        Some("mk-77 disk"),
    )
    .await
}

fn next(query: &str, page: &Value) -> String {
    format!(
        "{query}&list={}&cursor={}",
        page["list"].as_str().unwrap(),
        page["next_cursor"].as_str().unwrap()
    )
}

fn categories(rows: &[Value]) -> Vec<&str> {
    rows.iter()
        .map(|r| r["category"].as_str().unwrap())
        .collect()
}
