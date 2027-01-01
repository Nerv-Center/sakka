//! Races between a user's own writes, which write an audit row naming the
//! user in their transaction, and an administrator deleting that user.
//!
//! A media claim authorizes its work before its transaction, so the delete
//! can commit in between and the row must not name the missing account. On
//! PostgreSQL the row's foreign key also takes a key-share lock on the user's
//! row; asked for after rows the delete's cascade updates, it deadlocks with
//! the delete.
//!
//! Each test sends the user's request and the delete through the router, many
//! rounds in both start orders, and fails on a 500 or on a pair that does not
//! finish. From round to round the second request starts later, until the
//! first has had the time it takes alone. When the two meet is left to
//! chance. They run on either database.
//!
//! The delete holds the project's lock alone. Only the last steps of an upload
//! run without that lock, so only the upload can meet the delete inside the
//! database. The other tests check what each request answers when the other
//! one comes before it. The fixed order of the locks a media claim takes is
//! tested in `sakka_db::media::uploads`.

use crate::api::rbac_http_test::{create_test_user, grant_space_role, make_state, seed_space};
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use sakka_db::test_support::HANG_LIMIT;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tower::ServiceExt;

/// Rounds per start order.
const ROUNDS: usize = 150;
/// Requests sent alone per start order, to see how long the first one takes.
const ALONE: usize = 6;
const SPACE: &str = "lockorder";

struct Race {
    state: Arc<crate::serve::AppState>,
    admin: String,
    /// A space administrator who sets up categories.
    owner: String,
    _tmp: tempfile::TempDir,
}

fn request(
    method: Method,
    uri: &str,
    session: &str,
    body: Option<serde_json::Value>,
) -> Request<Body> {
    let builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("cookie", format!("sakka_session={session}"))
        .header("content-type", "application/json");
    builder
        .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))
        .unwrap()
}

impl Race {
    async fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let state = make_state(tmp.path()).await;
        seed_space(&state.pool, tmp.path(), SPACE, "public").await;
        let (_, admin) = create_test_user(
            &state.pool,
            "lock-order-admin",
            sakka_db::users::Role::Admin,
        )
        .await;
        let (owner_id, owner) =
            create_test_user(&state.pool, "lock-order-owner", sakka_db::users::Role::User).await;
        grant_space_role(&state.pool, owner_id, SPACE, "space-admin").await;
        Self {
            state,
            admin,
            owner,
            _tmp: tmp,
        }
    }

    /// Send a setup request; returns its status and body text.
    async fn send(&self, request: Request<Body>) -> (StatusCode, String) {
        use http_body_util::BodyExt;
        let response = crate::api::router(self.state.clone())
            .oneshot(request)
            .await
            .unwrap();
        let status = response.status();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, String::from_utf8_lossy(&body).into_owned())
    }

    /// A space administrator of [`SPACE`] for round `round`, with a session.
    async fn member(&self, round: usize, order: &str) -> (i64, String) {
        let (id, session) = create_test_user(
            &self.state.pool,
            &format!("lock-order-{order}-{round}"),
            sakka_db::users::Role::User,
        )
        .await;
        grant_space_role(&self.state.pool, id, SPACE, "space-admin").await;
        (id, session)
    }

    fn delete_user(&self, user: i64) -> Request<Body> {
        request(
            Method::DELETE,
            &format!("/admin/users/{user}"),
            &self.admin,
            None,
        )
    }

    /// Race `own` against deleting `user`. `own` starts first when
    /// `own_first`, the other one `delay` later. Returns the status `own` got,
    /// or a failure.
    async fn race(
        &self,
        user: i64,
        own: Request<Body>,
        own_first: bool,
        delay: Duration,
    ) -> Result<StatusCode, String> {
        let delete = self.delete_user(user);
        let barrier = Arc::new(tokio::sync::Barrier::new(2));
        let spawn = |request: Request<Body>, delay: Duration| {
            let barrier = barrier.clone();
            let app = crate::api::router(self.state.clone());
            tokio::spawn(async move {
                barrier.wait().await;
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
                tokio::time::timeout(HANG_LIMIT, async {
                    use http_body_util::BodyExt;
                    let response = app.oneshot(request).await.unwrap();
                    let status = response.status();
                    let body = response.into_body().collect().await.unwrap().to_bytes();
                    (status, String::from_utf8_lossy(&body).into_owned())
                })
                .await
            })
        };
        let (own_delay, delete_delay) = if own_first {
            (Duration::ZERO, delay)
        } else {
            (delay, Duration::ZERO)
        };
        let own = spawn(own, own_delay);
        let delete = spawn(delete, delete_delay);
        let (own, delete) = (own.await.unwrap(), delete.await.unwrap());
        match (own, delete) {
            (Ok((own, _)), Ok((delete, _)))
                if !own.is_server_error() && !delete.is_server_error() =>
            {
                Ok(own)
            }
            other => Err(format!("{other:?}")),
        }
    }
}

async fn run(label: &str, prepare: impl AsyncFn(&Race, usize, &str, i64, &str) -> Request<Body>) {
    let race = Race::new().await;
    let mut failures = Vec::new();
    let mut statuses = std::collections::BTreeMap::<(&str, u16), usize>::new();
    for (order, own_first) in [("own", true), ("delete", false)] {
        let mut alone = Duration::ZERO;
        for round in ROUNDS..ROUNDS + ALONE {
            let (user, session) = race.member(round, order).await;
            let own = prepare(&race, round, order, user, &session).await;
            let first = if own_first {
                own
            } else {
                race.delete_user(user)
            };
            let started = Instant::now();
            let (status, body) = race.send(first).await;
            assert!(
                status.is_success(),
                "{label}, {order} alone: {status} {body}"
            );
            // The first ones also open connections and prepare statements.
            if round >= ROUNDS + ALONE / 2 {
                alone = alone.max(started.elapsed());
            }
        }
        for round in 0..ROUNDS {
            let (user, session) = race.member(round, order).await;
            let own = prepare(&race, round, order, user, &session).await;
            let delay = alone.mul_f64(round as f64 / (ROUNDS - 1) as f64);
            match race.race(user, own, own_first, delay).await {
                Ok(status) => *statuses.entry((order, status.as_u16())).or_default() += 1,
                Err(failure) => failures.push(format!("{order} first, round {round}: {failure}")),
            }
        }
    }
    println!("{label}: the user's own request got {statuses:?} (first, status: pairs)");
    assert!(
        failures.is_empty(),
        "{label}: {} of {} pairs failed:\n{}",
        failures.len(),
        2 * ROUNDS,
        failures.join("\n")
    );
    let answered = |first: &str, range: std::ops::Range<u16>| {
        statuses
            .keys()
            .any(|(order, status)| *order == first && range.contains(status))
    };
    assert!(
        answered("own", 200..300),
        "{label}: the user's own request never came first: {statuses:?}"
    );
    assert!(
        answered("delete", 400..500),
        "{label}: the delete never came first: {statuses:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "slow account-delete race; run with --include-ignored"]
async fn own_media_delete_races_user_delete() {
    run(
        "media delete",
        async |race: &Race, round: usize, order: &str, user: i64, session: &str| {
            let filename = format!("{SPACE}/lock-{order}-{round}.png");
            let bytes = b"\x89PNG lock order";
            race.state
                .backend("local")
                .unwrap()
                .upload(&filename, bytes, "image/png")
                .await
                .unwrap();
            sakka_db::media::upsert(
                &race.state.pool,
                &sakka_db::media::MediaRow {
                    filename: filename.clone(),
                    content_type: "image/png".into(),
                    size: bytes.len() as i64,
                    sha256: "0".repeat(64),
                    uploaded_at: 1,
                    uploaded_by: Some(user),
                    backend: "local".into(),
                    is_private: false,
                    probe_json: None,
                },
            )
            .await
            .unwrap();
            request(Method::DELETE, &format!("/media/{filename}"), session, None)
        },
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "slow account-delete race; run with --include-ignored"]
async fn own_upload_races_user_delete() {
    run(
        "media upload",
        async |_: &Race, round: usize, order: &str, _: i64, session: &str| {
            let body = format!(
                "--part\r\nContent-Disposition: form-data; name=\"file\"; \
                 filename=\"lock-{order}-{round}.pdf\"\r\nContent-Type: application/pdf\r\n\r\n\
                 %PDF-1.4 {order} {round}\r\n--part--\r\n"
            );
            Request::post("/media")
                .header("cookie", format!("sakka_session={session}"))
                .header("content-type", "multipart/form-data; boundary=part")
                .body(Body::from(body))
                .unwrap()
        },
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "slow account-delete race; run with --include-ignored"]
async fn category_create_races_user_delete() {
    run(
        "category create",
        async |_race: &Race, round: usize, order: &str, _user: i64, session: &str| {
            request(
                Method::POST,
                &format!("/spaces/{SPACE}/categories"),
                session,
                Some(serde_json::json!({"name": format!("made {order} {round}")})),
            )
        },
    )
    .await;
}

async fn category(race: &Race, round: usize, order: &str, kind: &str) -> String {
    let name = format!("{kind} {order} {round}");
    let (status, body) = race
        .send(request(
            Method::POST,
            &format!("/spaces/{SPACE}/categories"),
            &race.owner,
            Some(serde_json::json!({"name": name})),
        ))
        .await;
    assert!(status.is_success(), "category setup: {status} {body}");
    name.replace(' ', "-")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "slow account-delete race; run with --include-ignored"]
async fn category_update_races_user_delete() {
    run(
        "category update",
        async |race: &Race, round: usize, order: &str, _user: i64, session: &str| {
            let slug = category(race, round, order, "updated").await;
            request(
                Method::PUT,
                &format!("/spaces/{SPACE}/categories/{slug}"),
                session,
                Some(serde_json::json!({"description": "changed"})),
            )
        },
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "slow account-delete race; run with --include-ignored"]
async fn category_delete_races_user_delete() {
    run(
        "category delete",
        async |race: &Race, round: usize, order: &str, _user: i64, session: &str| {
            let slug = category(race, round, order, "deleted").await;
            request(
                Method::DELETE,
                &format!("/spaces/{SPACE}/categories/{slug}"),
                session,
                Some(serde_json::json!({})),
            )
        },
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "slow account-delete race; run with --include-ignored"]
async fn invitation_create_races_user_delete() {
    run(
        "invitation create",
        async |_race: &Race, _round: usize, _order: &str, _user: i64, session: &str| {
            request(
                Method::POST,
                &format!("/spaces/{SPACE}/invitations"),
                session,
                Some(serde_json::json!({})),
            )
        },
    )
    .await;
}
