//! The seeded instance: three spaces with posts in every state, media, a
//! page, a theme, Git history, members and invitations, plus instance-level
//! items. Content is written through the real write routes where one exists,
//! so it takes the same path (files, rows, Git commits) as a real instance.

use super::markers::{Actor, Kind, Marker, Space};
use crate::api::rbac_http_test::{create_test_user, grant_space_role, make_state, seed_space};
use crate::serve::AppState;
use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use sakka_db::users::Role;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use tower::ServiceExt;

mod seeding;

pub(super) const CATEGORY: &str = "general";
/// A name no seeded item uses, for existence comparisons.
pub(super) const ABSENT: &str = "qznoitemn";
/// A well-formed managed post id no post has.
pub(super) const ABSENT_ID: &str = "00000000-0000-4000-8000-00000000f00d";

/// One response, read in full.
pub(super) struct Reply {
    pub(super) status: StatusCode,
    pub(super) headers: HeaderMap,
    pub(super) body: Bytes,
}

impl Reply {
    pub(super) fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    pub(super) fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

pub(super) struct World {
    _directory: TempDir,
    pub(super) state: Arc<AppState>,
    pub(super) app: Router,
    /// The reader routes outside `/api`: media files and the built site.
    site: Router,
    sessions: HashMap<Actor, String>,
    ids: HashMap<Actor, i64>,
    token: String,
    /// Space page key per space.
    pub(super) page_keys: HashMap<Space, String>,
    /// Publication operation id of each space page.
    pub(super) page_publications: HashMap<Space, String>,
    /// Publication operation id of each space's navigation.
    pub(super) navigation_publications: HashMap<Space, String>,
    /// Publication operation id of each space's portal.
    pub(super) portal_publications: HashMap<Space, String>,
    /// Slug of the instance sidebar; its title is the instance admin marker.
    pub(super) sidebar: String,
    /// Raw invitation token per space.
    pub(super) invitation_tokens: HashMap<Space, String>,
    /// Git commit of the older version of the published post per space.
    pub(super) old_commits: HashMap<Space, String>,
    /// User id of the member of each space.
    pub(super) member_ids: HashMap<Space, i64>,
    /// Investigation of the private space's published post.
    pub(super) investigation: String,
    /// Publication operation of the instance page.
    pub(super) instance_publication: Option<String>,
    /// Publication operation of the home Portal; its published text has no
    /// marker, its later draft the instance admin marker.
    pub(super) home_publication: String,
    /// Managed post id per space and managed kind.
    pub(super) managed_posts: HashMap<(Kind, Space), String>,
    /// Publication operation of the managed live post per space.
    pub(super) managed_publications: HashMap<Space, String>,
    /// A built-in component name.
    pub(super) component: String,
    /// The last site build.
    pub(super) build_id: String,
    /// Remix of the private media file per space; its label is that file's
    /// text marker.
    pub(super) remixes: HashMap<Space, i64>,
    /// Tag list and one of its tags: the instance list under `None`, offered
    /// to and added by every space, and each space's own list, named with the
    /// space's text marker.
    pub(super) tag_lists: HashMap<Option<Space>, (i64, i64)>,
}

/// Federated identity of the owner, who opted in to a public profile.
pub(super) const OWNER_IDENTITY: &str = "walk-owner@localhost";

/// Name of the seeded library module.
pub(super) const LIB_MODULE: &str = "walk-module";

/// Slug of the instance page.
pub(super) const INSTANCE_PAGE: &str = "walk-instance-page";
/// Codename of the operator's Git remote.
pub(super) const OPERATOR_REMOTE: &str = "walk-operator-remote";
/// How long the seeded investigation grant lasts from the moment it is
/// seeded.
pub(super) const INVESTIGATION_GRANT_SECONDS: i64 = 3000;

fn username(actor: Actor) -> &'static str {
    match actor {
        Actor::Owner => "walk-owner",
        Actor::Anonymous => "",
        Actor::Outsider => "walk-outsider",
        Actor::PublicWriter => "walk-public-writer",
        Actor::UnlistedAdmin => "walk-unlisted-admin",
        Actor::SiteAdmin => "walk-site-admin",
        Actor::Operator => "walk-operator",
        Actor::TokenAdmin => "walk-token-admin",
    }
}

/// The slug of the post of `kind` in `space`.
pub(super) fn post_slug(kind: Kind, space: Space) -> String {
    Marker::Item(kind, space).name()
}

/// The storage name of a media file of `kind` in `space`.
pub(super) fn media_name(kind: Kind, space: Space) -> String {
    format!("{}/{}.txt", space.slug(), Marker::Item(kind, space).name())
}

pub(super) fn codename(space: Space) -> String {
    format!("walk-repo-{}", space.visibility())
}

/// Removes walk directories left by earlier runs: the shared world lives in a
/// static and is never dropped.
fn remove_stale_directories() {
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let stale = entry
            .file_name()
            .to_string_lossy()
            .starts_with("sakka-read-walk-")
            && entry
                .metadata()
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|modified| modified.elapsed().ok())
                .is_some_and(|age| age > Duration::from_secs(6 * 3600));
        if stale {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

impl World {
    pub(super) fn id(&self, actor: Actor) -> i64 {
        self.ids[&actor]
    }

    /// The account `actor` acts as, or `None` for an anonymous caller.
    pub(super) fn auth_user(&self, actor: Actor) -> Option<crate::api::auth::AuthUser> {
        let id = *self.ids.get(&actor)?;
        let admin = matches!(
            actor,
            Actor::Owner | Actor::SiteAdmin | Actor::Operator | Actor::TokenAdmin
        );
        Some(crate::api::auth::AuthUser {
            id,
            username: username(actor).to_owned(),
            role: if admin { "admin" } else { "user" }.to_owned(),
        })
    }

    pub(super) fn request(
        &self,
        actor: Actor,
        method: Method,
        uri: &str,
        body: Option<Value>,
    ) -> Request<Body> {
        // The server's outer layer records the client address and origin of
        // every request. Localhost: the network policy admits every session
        // and token there, so each answer comes from the read checks.
        let local = std::net::IpAddr::from([127, 0, 0, 1]);
        let mut builder = Request::builder()
            .method(method)
            .uri(uri)
            .extension(crate::api::ClientIp(Some(local.to_string())))
            .extension(sakka_db::admission::Origin::network(local, local));
        match actor {
            Actor::Anonymous => {}
            // The token is created with the account's session.
            Actor::TokenAdmin if !self.token.is_empty() => {
                builder = builder.header(header::AUTHORIZATION, format!("Bearer {}", self.token));
            }
            other => {
                builder = builder.header(
                    header::COOKIE,
                    format!("sakka_session={}", self.sessions[&other]),
                );
            }
        }
        match body {
            Some(body) => builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string())),
            None => builder.body(Body::empty()),
        }
        .expect("request")
    }

    /// Sends `request` through the API router, or through the reader routes
    /// when `site` is set.
    pub(super) async fn send(&self, request: Request<Body>, site: bool) -> Reply {
        let router = if site { &self.site } else { &self.app };
        let response = router.clone().oneshot(request).await.expect("router");
        let status = response.status();
        let headers = response.headers().clone();
        let streams = headers
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.starts_with("text/event-stream"));
        let body = if streams {
            read_stream(response.into_body()).await
        } else {
            tokio::time::timeout(
                sakka_db::test_support::HANG_LIMIT,
                response.into_body().collect(),
            )
            .await
            .expect("response body in time")
            .map(|collected| collected.to_bytes())
            .unwrap_or_default()
        };
        Reply {
            status,
            headers,
            body,
        }
    }

    /// Requests `uri` as `actor`. A `site:` prefix sends the path to the
    /// reader routes instead of the API router.
    pub(super) async fn call(
        &self,
        actor: Actor,
        method: Method,
        uri: &str,
        body: Option<Value>,
    ) -> Reply {
        match uri.strip_prefix("site:") {
            Some(path) => {
                self.send(self.request(actor, method, path, body), true)
                    .await
            }
            None => {
                self.send(self.request(actor, method, uri, body), false)
                    .await
            }
        }
    }

    /// A seeding call that must succeed.
    async fn seed(&self, method: Method, uri: &str, body: Value) -> Value {
        let reply = self
            .call(Actor::Owner, method.clone(), uri, Some(body))
            .await;
        assert!(
            reply.status.is_success(),
            "seeding {method} {uri} answered {}: {}",
            reply.status,
            reply.text()
        );
        reply.json()
    }

    pub(super) async fn build() -> World {
        remove_stale_directories();
        let directory = tempfile::Builder::new()
            .prefix("sakka-read-walk-")
            .tempdir()
            .expect("project directory");
        let project = directory.path().to_path_buf();
        crate::commands::restore_default_theme(&project).expect("default theme");
        let state = make_state(&project).await;
        std::fs::write(
            project.join("sakka.toml"),
            format!(
                "title = \"Walk {}\"\nbase_url = \"http://localhost:8080\"\n",
                Marker::SitePublic.text()
            ),
        )
        .expect("write sakka.toml");

        let mut sessions = HashMap::new();
        let mut ids = HashMap::new();
        for actor in [
            Actor::Owner,
            Actor::Outsider,
            Actor::PublicWriter,
            Actor::UnlistedAdmin,
            Actor::SiteAdmin,
            Actor::Operator,
            Actor::TokenAdmin,
        ] {
            let role = match actor {
                Actor::Owner | Actor::SiteAdmin | Actor::Operator | Actor::TokenAdmin => {
                    Role::Admin
                }
                _ => Role::User,
            };
            let (id, session) = create_test_user(&state.pool, username(actor), role).await;
            ids.insert(actor, id);
            sessions.insert(actor, session);
        }
        for actor in [Actor::Owner, Actor::Operator] {
            sakka_db::operators::grant(&state.pool, ids[&actor])
                .await
                .expect("operator grant");
        }

        let mut member_ids = HashMap::new();
        for space in Space::ALL {
            let slug = space.slug();
            seed_space(&state.pool, &project, &slug, space.visibility()).await;
            let name = Marker::Item(Kind::Space, space).text();
            sqlx::query(sakka_db::sq(
                "UPDATE spaces SET name = $1, git_remote = $2 WHERE slug = $3",
            ))
            .bind(&name)
            .bind(codename(space))
            .bind(&slug)
            .execute(&state.pool)
            .await
            .expect("space name and remote");
            std::fs::write(
                project.join("content").join(&slug).join("_space.toml"),
                format!("name = \"{name}\"\nspace_type = \"blog\"\n"),
            )
            .expect("write _space.toml");
            sakka_db::categories::insert(
                &state.pool,
                &sakka_db::categories::CategoryRow {
                    space: slug.clone(),
                    slug: CATEGORY.into(),
                    name: CATEGORY.into(),
                    description: None,
                    icon: None,
                    color: None,
                    sort_order: 0,
                },
            )
            .await
            .expect("category");
            grant_space_role(&state.pool, ids[&Actor::Owner], &slug, "space-admin").await;
            let member = Marker::Item(Kind::Member, space).name();
            let (member_id, _) = create_test_user(&state.pool, &member, Role::User).await;
            grant_space_role(&state.pool, member_id, &slug, "reader").await;
            member_ids.insert(space, member_id);
        }
        grant_space_role(
            &state.pool,
            ids[&Actor::PublicWriter],
            &Space::Public.slug(),
            "author",
        )
        .await;
        grant_space_role(
            &state.pool,
            ids[&Actor::UnlistedAdmin],
            &Space::Unlisted.slug(),
            "space-admin",
        )
        .await;

        let app = crate::api::router(state.clone());
        let site = crate::serve::test_public_site(state.clone());
        let mut world = World {
            _directory: directory,
            state,
            app,
            site,
            sessions,
            ids,
            token: String::new(),
            page_keys: HashMap::new(),
            page_publications: HashMap::new(),
            navigation_publications: HashMap::new(),
            portal_publications: HashMap::new(),
            sidebar: String::new(),
            invitation_tokens: HashMap::new(),
            old_commits: HashMap::new(),
            member_ids,
            investigation: String::new(),
            instance_publication: None,
            home_publication: String::new(),
            managed_posts: HashMap::new(),
            managed_publications: HashMap::new(),
            component: String::new(),
            build_id: String::new(),
            remixes: HashMap::new(),
            tag_lists: HashMap::new(),
        };
        world.token = world
            .call(
                Actor::TokenAdmin,
                Method::POST,
                "/auth/tokens",
                Some(json!({"name": "walk token", "scope": "user"})),
            )
            .await
            .json()["token"]
            .as_str()
            .expect("API token")
            .to_owned();
        for space in Space::ALL {
            world.seed_space_content(space).await;
        }
        world.seed_instance_items().await;
        world.build_site().await;
        world
    }

    /// A world over `state`, whose project directory is `directory`, with
    /// every value this world recorded while it was seeded.
    pub(super) fn with_state(&self, directory: TempDir, state: Arc<AppState>) -> World {
        World {
            _directory: directory,
            app: crate::api::router(state.clone()),
            site: crate::serve::test_public_site(state.clone()),
            state,
            sessions: self.sessions.clone(),
            ids: self.ids.clone(),
            token: self.token.clone(),
            page_keys: self.page_keys.clone(),
            page_publications: self.page_publications.clone(),
            navigation_publications: self.navigation_publications.clone(),
            portal_publications: self.portal_publications.clone(),
            sidebar: self.sidebar.clone(),
            invitation_tokens: self.invitation_tokens.clone(),
            old_commits: self.old_commits.clone(),
            member_ids: self.member_ids.clone(),
            investigation: self.investigation.clone(),
            instance_publication: self.instance_publication.clone(),
            home_publication: self.home_publication.clone(),
            managed_posts: self.managed_posts.clone(),
            managed_publications: self.managed_publications.clone(),
            component: self.component.clone(),
            build_id: self.build_id.clone(),
            remixes: self.remixes.clone(),
            tag_lists: self.tag_lists.clone(),
        }
    }

    /// Polls a status route as the owner until its operation is finished.
    pub(super) async fn wait_until_done(&self, uri: &str) -> Value {
        for _ in 0..600 {
            let reply = self.call(Actor::Owner, Method::GET, uri, None).await;
            let status = reply.json()["status"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            if matches!(status.as_str(), "succeeded" | "failed" | "interrupted") {
                assert_eq!(status, "succeeded", "{uri}: {}", reply.text());
                return reply.json();
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("{uri} did not finish in time");
    }

    /// Runs the site build through `POST /build` and waits for it.
    pub(super) async fn build_site(&mut self) {
        let operation = self.seed(Method::POST, "/build", json!({})).await;
        let id = operation["id"].as_str().expect("build id").to_owned();
        self.wait_until_done(&format!("/build/{id}")).await;
        self.build_id = id;
    }
}

/// Reads an event stream, which never ends, for two seconds and keeps the
/// events that arrived.
async fn read_stream(mut body: Body) -> Bytes {
    let mut collected = Vec::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while let Ok(Some(Ok(frame))) = tokio::time::timeout_at(deadline, body.frame()).await {
        if let Some(data) = frame.data_ref() {
            collected.extend_from_slice(data);
        }
    }
    Bytes::from(collected)
}
