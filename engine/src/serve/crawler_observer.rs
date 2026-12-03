//! Observe successful content responses without buffering or denying them.
use super::AppState;
use axum::{
    body::{Body, BodyDataStream, Bytes},
    http::{HeaderMap, Method, header},
    response::Response,
};
use mamori::crawlers::{
    identity::IdentityVerdict,
    observation::{CollectionLease, ObservationConfig, ObservationMode},
};
use std::{
    collections::HashMap,
    net::IpAddr,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    time::{Duration, Instant},
};
use tokio_stream::Stream;

pub(crate) const AUDIT_ACTION: &str = "crawler.observation";
#[derive(Clone, Copy)]
pub(crate) enum Surface {
    Reader,
    Api,
}
pub(crate) struct Candidate {
    ip: IpAddr,
    ua: String,
    account: Option<i64>,
    document: Option<String>,
    identity: IdentityVerdict,
}

fn eligible(path: &str, surface: Surface) -> bool {
    if matches!(surface, Surface::Api) {
        return true;
    }
    if path.starts_with("/static/")
        || path.starts_with("/media/")
        || path.starts_with("/_kanri")
        || path.starts_with("/api/")
        || path.starts_with("/invite/")
        || path.starts_with("/.well-known/")
        || path == crate::CRAWLER_TRAP_PATH
        || matches!(path, "/robots.txt" | "/sitemap.xml" | "/favicon.ico")
    {
        return false;
    }
    let last = path.rsplit('/').next().unwrap_or("");
    !last.contains('.')
        || [".html", ".xml", ".rss", ".atom", ".json"]
            .iter()
            .any(|suffix| last.ends_with(suffix))
}

fn document_key(path: &str, surface: Surface) -> Option<String> {
    let path = path
        .split('?')
        .next()
        .unwrap_or(path)
        .trim_end_matches('/')
        .trim_end_matches("/index.html");
    let path = if matches!(surface, Surface::Api) {
        path.strip_prefix("/api").unwrap_or(path)
    } else {
        path
    };
    let parts: Vec<_> = path.split('/').filter(|v| !v.is_empty()).collect();
    match (surface, parts.as_slice()) {
        (Surface::Api, ["spaces", space, category, "posts", slug]) => {
            Some(format!("post/{space}/{category}/{slug}"))
        }
        (Surface::Api, _) => None,
        (Surface::Reader, [prefix, space, category, slug])
            if ["blogs", "wikis", "notes"].contains(prefix) =>
        {
            Some(format!("post/{space}/{category}/{slug}"))
        }
        _ if path.ends_with(".xml") || path.ends_with(".rss") || path.ends_with(".atom") => None,
        _ => Some(format!("page/{path}")),
    }
}

pub(crate) async fn prepare(
    state: &AppState,
    headers: HeaderMap,
    origin: sakka_db::admission::Origin,
    path: String,
    method: Method,
    ip: String,
    surface: Surface,
) -> Option<Candidate> {
    if method != Method::GET
        || state.collection_observer.config().mode == ObservationMode::Off
        || !eligible(&path, surface)
    {
        return None;
    }
    let ip = ip.parse::<IpAddr>().ok()?.to_canonical();
    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let identity = state.crawler_identity.verify(&ua, ip, Instant::now());
    let account = crate::api::posts::try_extract_auth(state, origin, &headers)
        .await
        .map(|user| user.id)
        .filter(|id| *id > 0);
    Some(Candidate {
        ip,
        ua,
        account,
        document: document_key(&path, surface),
        identity,
    })
}

pub(crate) fn wrap(state: &AppState, candidate: Option<Candidate>, response: Response) -> Response {
    let Some(candidate) = candidate else {
        return response;
    };
    if !response.status().is_success() {
        return response;
    }
    let kind = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("");
    if !matches!(
        kind,
        "text/html"
            | "application/json"
            | "application/rss+xml"
            | "application/atom+xml"
            | "application/xml"
            | "text/xml"
    ) {
        return response;
    }
    let Some(lease) = state.collection_observer.begin(
        candidate.ip,
        &candidate.ua,
        candidate.account,
        candidate.document.as_deref(),
        candidate.identity,
        Instant::now(),
    ) else {
        return response;
    };
    let (parts, body) = response.into_parts();
    Response::from_parts(
        parts,
        Body::from_stream(MeteredStream {
            inner: body.into_data_stream(),
            lease: Some(lease),
        }),
    )
}

struct MeteredStream {
    inner: BodyDataStream,
    lease: Option<CollectionLease>,
}
impl Stream for MeteredStream {
    type Item = Result<Bytes, axum::Error>;
    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        match Pin::new(&mut this.inner).poll_next(cx) {
            Poll::Ready(Some(Ok(bytes))) => {
                if let Some(lease) = &this.lease {
                    lease.add_bytes(bytes.len() as u64, Instant::now());
                }
                Poll::Ready(Some(Ok(bytes)))
            }
            Poll::Ready(end) => {
                this.lease.take();
                Poll::Ready(end)
            }
            Poll::Pending => Poll::Pending,
        }
    }
}

/// Read Sakka's `crawler.observation_*` settings. A missing, unparsable, zero
/// or out-of-range value keeps the default for that limit.
fn observation_config(values: &HashMap<String, String>) -> ObservationConfig {
    const MIB: u64 = 1024 * 1024;
    let mut config = ObservationConfig::default();
    if values
        .get("crawler.observation_mode")
        .is_some_and(|mode| mode == "off")
    {
        config.mode = ObservationMode::Off;
    }
    let number = |key: &str, default: u64, max: u64| {
        values
            .get(key)
            .and_then(|value| value.parse::<u64>().ok())
            .filter(|value| *value > 0 && *value <= max)
            .unwrap_or(default)
    };
    let limits = &mut config.limits;
    limits.requests = number("crawler.observation_requests", limits.requests, 100_000);
    limits.documents = number("crawler.observation_documents", limits.documents, 500);
    limits.bytes = number("crawler.observation_mib", limits.bytes / MIB, 1024) * MIB;
    limits.concurrent = number("crawler.observation_concurrent", limits.concurrent, 128);
    config
}

pub(crate) async fn refresh_config(state: &AppState) -> anyhow::Result<()> {
    let values = sakka_db::settings::get_all(&state.pool).await?;
    state
        .collection_observer
        .configure(observation_config(&values));
    Ok(())
}

/// Write up to ten queued observations as audit rows. The row is the
/// observation itself: no request waits on it and no other change depends on
/// it, so a failed insert is counted as a delivery failure.
async fn deliver_observations(state: &AppState) {
    // The producer caps new events per minute and the queue capacity.
    // One writer performs bounded work; no task is spawned per request.
    for event in state.collection_observer.drain(10) {
        let Ok(detail) = serde_json::to_string(&event) else {
            state.collection_observer.record_delivery_failure();
            continue;
        };
        if let Err(error) = sakka_db::audit::log(
            &state.pool,
            event.account_id,
            AUDIT_ACTION,
            Some("crawler"),
            None,
            Some(&detail),
            Some(&event.ip.to_string()),
        )
        .await
        {
            state.collection_observer.record_delivery_failure();
            tracing::warn!(%error, "could not persist crawler observation");
        }
    }
}

pub(crate) fn spawn_workers(state: &Arc<AppState>) {
    let weak = Arc::downgrade(state);
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut last_config = Instant::now();
        loop {
            tick.tick().await;
            let Some(state) = weak.upgrade() else {
                break;
            };
            if last_config.elapsed().as_secs() >= 60 {
                if let Err(error) = refresh_config(&state).await {
                    tracing::warn!(%error, "retaining last known crawler observation configuration");
                }
                last_config = Instant::now();
            }
            deliver_observations(&state).await;
        }
    });
    let weak = Arc::downgrade(state);
    tokio::spawn(async move {
        let mut retry_at = Instant::now();
        loop {
            let Some(state) = weak.upgrade() else {
                break;
            };
            if state.collection_observer.config().mode == ObservationMode::Observe
                && Instant::now() >= retry_at
            {
                let store = state.crawler_identity.clone();
                let result =
                    tokio::task::spawn_blocking(move || store.refresh(Instant::now())).await;
                let delay = match result {
                    Ok(Ok(())) => 6 * 3600,
                    other => {
                        tracing::warn!(
                            ?other,
                            "crawler identity refresh incomplete; cached freshness still applies"
                        );
                        300
                    }
                };
                retry_at = Instant::now() + Duration::from_secs(delay);
            }
            drop(state);
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::response::IntoResponse;
    fn settings(values: &[(&str, &str)]) -> ObservationConfig {
        observation_config(
            &values
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect(),
        )
    }

    #[test]
    fn observation_settings_read_every_key_at_its_upper_bound() {
        let config = settings(&[
            ("crawler.observation_mode", "off"),
            ("crawler.observation_requests", "100000"),
            ("crawler.observation_documents", "500"),
            ("crawler.observation_mib", "1024"),
            ("crawler.observation_concurrent", "128"),
        ]);
        assert_eq!(config.mode, ObservationMode::Off);
        assert_eq!(config.limits.requests, 100_000);
        assert_eq!(config.limits.documents, 500);
        assert_eq!(config.limits.bytes, 1024 * 1024 * 1024);
        assert_eq!(config.limits.concurrent, 128);
    }

    #[test]
    fn observation_settings_outside_their_bounds_keep_the_defaults() {
        let defaults = ObservationConfig::default();
        assert_eq!(settings(&[]), defaults);
        for (requests, documents, mib, concurrent) in [
            ("0", "0", "0", "0"),
            ("100001", "501", "1025", "129"),
            ("many", "-1", "1.5", ""),
        ] {
            assert_eq!(
                settings(&[
                    ("crawler.observation_requests", requests),
                    ("crawler.observation_documents", documents),
                    ("crawler.observation_mib", mib),
                    ("crawler.observation_concurrent", concurrent),
                ]),
                defaults
            );
        }
    }

    #[test]
    fn crawler_observation_normalizes_article_views_and_ignores_assets() {
        let api = document_key(
            "/api/spaces/example/general/posts/hello?token=secret",
            Surface::Api,
        );
        assert_eq!(
            api,
            document_key("/blogs/example/general/hello/index.html", Surface::Reader)
        );
        assert_eq!(
            api,
            document_key("/blogs/example/general/hello/", Surface::Reader)
        );
        assert_eq!(document_key("/api/spaces", Surface::Api), None);
        for path in [
            "/static/style.css",
            "/media/picture.png",
            "/favicon.ico",
            "/robots.txt",
            "/sitemap.xml",
        ] {
            assert!(!eligible(path, Surface::Reader));
        }
    }
    #[tokio::test]
    async fn crawler_observation_stream_preserves_response_and_records_payload_bytes() {
        let tmp = tempfile::tempdir().unwrap();
        let pool = sakka_db::test_support::pool().await;
        let state = super::super::test_app_state(tmp.path(), pool).await;
        let mut config = ObservationConfig::default();
        config.limits.bytes = 2;
        state.collection_observer.configure(config);
        let candidate = prepare(
            &state,
            HeaderMap::new(),
            crate::api::request_origin(&axum::http::Extensions::new()),
            "/blogs/example/general/hello".into(),
            Method::GET,
            "192.0.2.1".into(),
            Surface::Reader,
        )
        .await;
        let response = (
            [
                (header::CONTENT_TYPE, "text/html"),
                (header::ETAG, "same-tag"),
            ],
            "unchanged",
        )
            .into_response();
        let response = wrap(&state, candidate, response);
        assert_eq!(response.headers()[header::ETAG], "same-tag");
        assert_eq!(
            axum::body::to_bytes(response.into_body(), 100)
                .await
                .unwrap(),
            "unchanged"
        );
        let events = state.collection_observer.drain(128);
        assert!(events.iter().any(|event| event.reason
            == mamori::crawlers::observation::ObservationReason::Bytes
            && event.counts.bytes == 9));
    }
}
