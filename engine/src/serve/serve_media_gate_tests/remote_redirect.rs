//! `/media` sends a reader who may see a file on a remote storage to that
//! storage, and gives everyone else the answer for a file that does not exist.

use super::*;
use axum::body::Body;
use axum::http::{HeaderMap, Request, header};
use sakka_db::media::MediaRow;
use sakka_db::users::Role;
use sakka_media::{MediaBackend, MediaEntry};
use tokio::sync::Notify;
use tower::ServiceExt;

const CONFIG: &str = "title = 'Media'
base_url = 'http://localhost'
[media.backends.local]
type = 'local'
[media.backends.cold]
type = 's3'
public_url = 'https://cdn.example/files'
[media.backends.bare]
type = 's3'
[media.backends.stopped]
type = 's3'
public_url = 'https://stopped.example'
";

/// A remote storage that signs addresses and holds nothing.
struct Signing;

#[async_trait::async_trait]
impl MediaBackend for Signing {
    async fn upload(&self, _: &str, _: &[u8], _: &str) -> anyhow::Result<MediaEntry> {
        anyhow::bail!("not used")
    }
    async fn get(&self, _: &str) -> anyhow::Result<Vec<u8>> {
        anyhow::bail!("not used")
    }
    async fn delete(&self, _: &str) -> anyhow::Result<()> {
        anyhow::bail!("not used")
    }
    async fn list(&self) -> anyhow::Result<Vec<MediaEntry>> {
        anyhow::bail!("not used")
    }
    async fn rename(&self, _: &str, _: &str) -> anyhow::Result<MediaEntry> {
        anyhow::bail!("not used")
    }
    async fn presigned_url(&self, filename: &str, expiry_secs: u32) -> Option<String> {
        Some(format!(
            "https://signed.example/{filename}?expires={expiry_secs}"
        ))
    }
}

pub(super) type Answer = (StatusCode, HeaderMap, Vec<u8>);

pub(super) struct Site {
    _project: TempDir,
    pub(super) state: Arc<AppState>,
    pub(super) member: i64,
    pub(super) outsider: i64,
    pub(super) uploader: i64,
}

impl Site {
    pub(super) async fn new() -> Self {
        let project = TempDir::new().unwrap();
        std::fs::write(project.path().join("sakka.toml"), CONFIG).unwrap();
        let pool = sakka_db::test_support::pool().await;
        let mut state = test_app_state(project.path(), pool.clone()).await;
        for name in ["cold", "bare"] {
            state.media_backends.insert(name.into(), Arc::new(Signing));
        }
        for slug in ["vault", "other"] {
            sqlx::query("INSERT INTO spaces (slug, name, visibility) VALUES ($1, $2, 'private')")
                .bind(slug)
                .bind(slug)
                .execute(&pool)
                .await
                .unwrap();
        }
        let mut users = Vec::new();
        for (name, space) in [
            ("member", Some("vault")),
            ("outsider", Some("other")),
            ("uploader", None),
        ] {
            let id = sakka_db::users::create(&pool, name, "unused", Role::User)
                .await
                .unwrap();
            if let Some(space) = space {
                sakka_db::permissions::set(&pool, id, space, "author")
                    .await
                    .unwrap();
            }
            users.push(id);
        }
        for (filename, backend, is_private) in [
            ("open file.png", "cold", false),
            ("mine.png", "cold", true),
            ("vault/plan.png", "cold", false),
            ("vault/secret.png", "cold", true),
            ("vault/clip.mp4", "cold", false),
            ("bare.png", "bare", false),
            ("stopped.png", "stopped", false),
            ("photo.jpg", "cold", false),
        ] {
            let row = MediaRow {
                filename: filename.into(),
                content_type: "image/png".into(),
                size: 1,
                sha256: format!("sha-{filename}"),
                uploaded_at: 1,
                uploaded_by: Some(users[2]),
                backend: backend.into(),
                is_private,
                probe_json: None,
            };
            sakka_db::media::upsert(&pool, &row).await.unwrap();
        }
        Self {
            _project: project,
            state: Arc::new(state),
            member: users[0],
            outsider: users[1],
            uploader: users[2],
        }
    }

    pub(super) async fn request(
        &self,
        method: &str,
        name: &str,
        user: Option<i64>,
    ) -> Request<Body> {
        let mut request = match user {
            Some(user) => authed_request(&self.state, user).await,
            None => anon_request(),
        };
        *request.method_mut() = method.parse().unwrap();
        *request.uri_mut() = format!("/media/{name}").parse().unwrap();
        request
    }

    pub(super) async fn send(&self, request: Request<Body>) -> Answer {
        let response = axum::Router::new()
            .route("/media/{*path}", axum::routing::get(serve_media))
            .with_state(self.state.clone())
            .oneshot(request)
            .await
            .unwrap();
        let (parts, body) = response.into_parts();
        let body = axum::body::to_bytes(body, 4096).await.unwrap();
        (parts.status, parts.headers, body.to_vec())
    }

    pub(super) async fn get(&self, name: &str, user: Option<i64>) -> Answer {
        self.send(self.request("GET", name, user).await).await
    }
}

pub(super) fn assert_redirect(
    (status, headers, body): &Answer,
    location: &str,
    cache: Option<&str>,
) {
    assert_eq!(*status, StatusCode::FOUND);
    assert_eq!(headers[header::LOCATION], location);
    assert_eq!(
        headers
            .get(header::CACHE_CONTROL)
            .map(|value| value.to_str().unwrap()),
        cache
    );
    assert!(body.is_empty());
}

#[tokio::test]
async fn a_public_file_redirects_to_its_public_address() {
    let site = Site::new().await;
    let location = "https://cdn.example/files/open%20file.png";
    for method in ["GET", "HEAD"] {
        let request = site.request(method, "open%20file.png", None).await;
        assert_redirect(&site.send(request).await, location, None);
    }

    let mut response = serve_media(
        axum::extract::State(site.state.clone()),
        axum::extract::Path("open file.png".to_owned()),
        anon_request(),
    )
    .await
    .into_response();
    apply_cache_headers("/media/open file.png", &mut response);
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "public, no-cache"
    );
}

#[tokio::test]
async fn a_storage_without_a_public_address_gives_a_signed_one() {
    let site = Site::new().await;
    for method in ["GET", "HEAD"] {
        let request = site.request(method, "bare.png", None).await;
        assert_redirect(
            &site.send(request).await,
            "https://signed.example/bare.png?expires=3600",
            Some("private, no-store"),
        );
    }
}

#[tokio::test]
async fn readers_of_a_private_file_get_a_signed_address() {
    let site = Site::new().await;
    for (name, user) in [
        ("vault/plan.png", site.member),
        ("vault/secret.png", site.member),
        ("mine.png", site.uploader),
    ] {
        let location = format!("https://signed.example/{name}?expires=3600");
        for method in ["GET", "HEAD"] {
            let request = site.request(method, name, Some(user)).await;
            assert_redirect(
                &site.send(request).await,
                &location,
                Some("private, no-store"),
            );
        }
    }
}

#[tokio::test]
async fn every_refusal_equals_the_answer_for_a_missing_file() {
    let site = Site::new().await;
    let missing = site.get("missing.png", None).await;
    assert_eq!(missing.0, StatusCode::NOT_FOUND);
    let missing_head = site
        .send(site.request("HEAD", "missing.png", None).await)
        .await;
    for (name, user) in [
        ("vault/plan.png", None),
        ("vault/secret.png", None),
        ("mine.png", None),
        ("vault/plan.png", Some(site.outsider)),
        ("vault/secret.png", Some(site.outsider)),
        ("mine.png", Some(site.outsider)),
        ("mine.png", Some(site.member)),
        ("vault/missing.png", Some(site.member)),
        ("vault/missing.png", None),
        // The storage has no running client.
        ("stopped.png", None),
        // Only a file it may be a variant of has a row.
        ("photo.webp", None),
    ] {
        assert_eq!(site.get(name, user).await, missing, "{name} for {user:?}");
        let head = site.send(site.request("HEAD", name, user).await).await;
        assert_eq!(head, missing_head, "HEAD {name} for {user:?}");
    }
}

#[tokio::test]
async fn a_file_that_turns_private_during_the_request_is_refused() {
    let site = Site::new().await;
    let missing = site.get("missing.png", None).await;
    let (reached, release) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let mut request = site.request("GET", "open%20file.png", None).await;
    request
        .extensions_mut()
        .insert((reached.clone(), release.clone()));
    let (answer, ()) = tokio::join!(site.send(request), async {
        reached.notified().await;
        let _ = crate::api::media::set_visibility(
            axum::extract::State(site.state.clone()),
            axum::Extension(crate::api::auth::AuthUser {
                id: site.uploader,
                username: "uploader".into(),
                role: "user".into(),
            }),
            crate::api::media::test_session_headers(&site.state.pool, site.uploader).await,
            axum::extract::Path("open file.png".to_owned()),
            axum::Json(crate::api::media::SetVisibilityRequest { is_private: true }),
        )
        .await
        .unwrap();
        release.notify_one();
    });
    assert_eq!(answer, missing);
}

#[tokio::test]
async fn no_page_names_the_host_that_files_are_signed_for() {
    let site = Site::new().await;
    let (_, headers, _) = site.get("vault/clip.mp4", Some(site.member)).await;
    let location = headers[header::LOCATION].to_str().unwrap();
    assert!(location.starts_with("https://signed.example/"));

    let default = HeaderValue::from_static("default-src 'self'");
    let pages = axum::Router::new()
        .route(
            "/",
            axum::routing::get(|| async { axum::response::Html("page") }),
        )
        .layer(axum::middleware::from_fn_with_state(
            (site.state.clone(), Some(default)),
            media_sources::page_policy,
        ));
    let mut made_up = anon_request();
    made_up.headers_mut().insert(
        header::COOKIE,
        HeaderValue::from_static("sakka_session=made-up"),
    );
    let mut answers = Vec::new();
    for request in [
        anon_request(),
        authed_request(&site.state, site.member).await,
        made_up,
    ] {
        let answer = pages.clone().oneshot(request).await.unwrap();
        answers.push(("'self'", answer));
    }
    let mut admin = axum::response::Html("<main>Admin</main>").into_response();
    let storages = media_sources::for_pages(&site.state).await;
    crate::serve::policy::apply_cms_headers(&mut admin, &storages);
    answers.push(("'self' blob:", admin));

    for (own, answer) in answers {
        let policy = answer.headers()[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap();
        let sources = policy
            .split("; ")
            .find_map(|directive| directive.strip_prefix("media-src "));
        assert_eq!(
            sources,
            Some(format!("{own} https://cdn.example/files/ https://stopped.example/").as_str())
        );
        for value in answer.headers().values() {
            assert!(!value.to_str().unwrap().contains("signed.example"));
        }
    }
}
