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
}

/// Federated identity of the owner, who opted in to a public profile.
pub(super) const OWNER_IDENTITY: &str = "walk-owner@localhost";

/// Name of the seeded library module.
pub(super) const LIB_MODULE: &str = "walk-module";

/// Slug of the instance page.
pub(super) const INSTANCE_PAGE: &str = "walk-instance-page";
/// Codename of the operator's Git remote.
pub(super) const OPERATOR_REMOTE: &str = "walk-operator-remote";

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
    async fn send(&self, request: Request<Body>, site: bool) -> Reply {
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
            tokio::time::timeout(Duration::from_secs(60), response.into_body().collect())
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

    async fn create_post(
        &self,
        space: Space,
        kind: Kind,
        title: String,
        body: String,
        extra: Value,
    ) {
        // Every post links to the published post of its own space and of the
        // public space, so backlink lists have something to leak. The current
        // version of each published post keeps its link to the public space.
        let body = format!(
            "{body}\n\n[[{}]] [[{}]]\n",
            post_slug(Kind::Published, space),
            post_slug(Kind::Published, Space::Public)
        );
        let mut payload = json!({
            "title": title,
            "slug": post_slug(kind, space),
            "body": body,
            "tags": [post_slug(kind, space)],
            "draft": false,
            "visibility": "public",
            "date": "2026-01-01",
        });
        for (key, value) in extra.as_object().expect("object") {
            payload[key] = value.clone();
        }
        self.seed(
            Method::POST,
            &format!("/spaces/{}/{CATEGORY}/posts", space.slug()),
            payload,
        )
        .await;
    }

    async fn seed_space_content(&mut self, space: Space) {
        let slug = space.slug();
        let text = |kind: Kind| Marker::Item(kind, space).text();

        // Published post: its first version carries the old-version marker,
        // the current one the published marker.
        self.create_post(
            space,
            Kind::Published,
            text(Kind::Published),
            format!("Older version {}", text(Kind::OldVersion)),
            json!({}),
        )
        .await;
        self.seed(
            Method::PUT,
            &format!(
                "/spaces/{slug}/{CATEGORY}/posts/{}",
                post_slug(Kind::Published, space)
            ),
            json!({"body": format!(
                "Current version {}

[[{}]]
",
                text(Kind::Published),
                post_slug(Kind::Published, Space::Public)
            )}),
        )
        .await;
        let history = self
            .call(
                Actor::Owner,
                Method::GET,
                &format!(
                    "/git/history/{slug}/{CATEGORY}/{}",
                    post_slug(Kind::Published, space)
                ),
                None,
            )
            .await;
        if let Some(oldest) = history
            .json()
            .as_array()
            .and_then(|commits| commits.last())
            .and_then(|commit| commit["full_id"].as_str())
        {
            self.old_commits.insert(space, oldest.to_owned());
        }

        self.create_post(
            space,
            Kind::Draft,
            text(Kind::Draft),
            format!("Draft body {}", text(Kind::Draft)),
            json!({"draft": true}),
        )
        .await;
        self.create_post(
            space,
            Kind::Scheduled,
            text(Kind::Scheduled),
            format!("Scheduled body {}", text(Kind::Scheduled)),
            json!({"publish_at": "2099-01-01T00:00:00Z"}),
        )
        .await;
        self.create_post(
            space,
            Kind::PrivatePost,
            text(Kind::PrivatePost),
            format!("Private body {}", text(Kind::PrivatePost)),
            json!({"visibility": "private"}),
        )
        .await;
        // A private post needs an explicit grant, even for its author.
        self.seed(
            Method::POST,
            &format!(
                "/admin/posts/{slug}/{CATEGORY}/{}/access",
                post_slug(Kind::PrivatePost, space)
            ),
            json!({"user_id": self.id(Actor::Owner)}),
        )
        .await;
        self.create_post(
            space,
            Kind::Trashed,
            text(Kind::Trashed),
            format!("Trashed body {}", text(Kind::Trashed)),
            json!({}),
        )
        .await;
        let trashed = self
            .call(
                Actor::Owner,
                Method::DELETE,
                &format!(
                    "/spaces/{slug}/{CATEGORY}/posts/{}",
                    post_slug(Kind::Trashed, space)
                ),
                None,
            )
            .await;
        assert!(
            trashed.status.is_success(),
            "trash answered {}: {}",
            trashed.status,
            trashed.text()
        );

        for (kind, private) in [(Kind::PublicMedia, false), (Kind::PrivateMedia, true)] {
            self.seed_media(&media_name(kind, space), &text(kind), private)
                .await;
        }
        let remix = sakka_db::media_remixes::create(
            &self.state.pool,
            &media_name(Kind::PrivateMedia, space),
            &text(Kind::PrivateMedia),
            "{}",
        )
        .await
        .expect("remix");
        self.remixes.insert(space, remix);

        self.seed_theme(space).await;
        self.seed_page(space).await;
        self.seed_navigation(space).await;
        self.seed_portal(space).await;
        self.seed_managed(space).await;

        let invitation = self
            .seed(
                Method::POST,
                &format!("/spaces/{slug}/invitations"),
                json!({
                    "role": "reader",
                    "email": format!("{}@example.test", Marker::Item(Kind::Invitation, space).name()),
                    "message": text(Kind::Invitation),
                }),
            )
            .await;
        self.invitation_tokens.insert(
            space,
            invitation["token"].as_str().expect("token").to_owned(),
        );
    }

    async fn seed_media(&self, filename: &str, text: &str, private: bool) {
        use sha2::Digest;
        let bytes = format!("Media file {text}\n").into_bytes();
        self.state
            .default_media_backend()
            .upload_new(filename, &bytes, "text/plain")
            .await
            .expect("media upload");
        sakka_db::media::upsert(
            &self.state.pool,
            &sakka_db::media::MediaRow {
                filename: filename.into(),
                content_type: "text/plain".into(),
                size: bytes.len() as i64,
                sha256: sha2::Sha256::digest(&bytes)
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect(),
                uploaded_at: 1,
                uploaded_by: Some(self.id(Actor::Owner)),
                backend: "local".into(),
                is_private: private,
                probe_json: None,
            },
        )
        .await
        .expect("media row");
    }

    async fn seed_theme(&self, space: Space) {
        let name = Marker::Item(Kind::Theme, space).name();
        crate::commands::restore_default_theme_at(
            &self.state.project_dir.join("themes").join(&name),
        )
        .expect("theme copy");
        self.seed(
            Method::PUT,
            "/theme-assignments",
            json!({"scope": format!("space.{}", space.slug()), "theme_slug": name}),
        )
        .await;
    }

    async fn seed_page(&mut self, space: Space) {
        let slug = space.slug();
        let marker = Marker::Item(Kind::Page, space);
        let page = self
            .seed(
                Method::POST,
                &format!("/spaces/{slug}/pages"),
                json!({"title": marker.text(), "slug": marker.name()}),
            )
            .await;
        let key = page["key"].as_str().expect("page key").to_owned();
        let mut draft = page["draft"].clone();
        draft["document"]["sections"] = json!([{
            "id": "copy", "name": "Copy", "type": "text",
            "body": format!("Page body {}", marker.text()),
        }]);
        self.seed(
            Method::PUT,
            &format!("/spaces/{slug}/pages/{key}/editor"),
            json!({"draft": draft, "expected_revision": 1}),
        )
        .await;
        let published = self
            .seed(
                Method::POST,
                &format!("/spaces/{slug}/pages/{key}/publish"),
                json!({"expected_revision": 2, "request_id": format!("walk-page-{slug}")}),
            )
            .await;
        let id = published["id"]
            .as_str()
            .expect("page publication id")
            .to_owned();
        self.wait_until_done(&format!("/spaces/{slug}/pages/{key}/publications/{id}"))
            .await;
        self.page_publications.insert(space, id);
        self.page_keys.insert(space, key);
    }

    async fn seed_navigation(&mut self, space: Space) {
        let slug = space.slug();
        let catalog = self
            .call(
                Actor::Owner,
                Method::GET,
                &format!("/spaces/{slug}/navigation/catalog"),
                None,
            )
            .await
            .json();
        let menu = catalog["slots"][0]["id"]
            .as_str()
            .expect("menu slot")
            .to_owned();
        let draft = json!({"version": 1, "menus": {menu: [{
            "id": "walk", "label": "Walk", "new_tab": false,
            "target": {"kind": "url", "url": "https://example.invalid/"},
        }]}});
        self.seed(
            Method::PUT,
            &format!("/spaces/{slug}/navigation/editor"),
            json!({"draft": draft, "expected_revision": 0}),
        )
        .await;
        let published = self
            .seed(
                Method::POST,
                &format!("/spaces/{slug}/navigation/publish"),
                json!({"expected_revision": 1, "request_id": format!("walk-navigation-{slug}")}),
            )
            .await;
        let id = published["id"]
            .as_str()
            .expect("navigation publication id")
            .to_owned();
        self.wait_until_done(&format!("/spaces/{slug}/navigation/publications/{id}"))
            .await;
        self.navigation_publications.insert(space, id);
    }

    async fn seed_portal(&mut self, space: Space) {
        let slug = space.slug();
        let draft = json!({"document": {"version": 2, "sections": [{
            "id": "copy", "name": "Copy", "type": "text",
            "body": format!("Portal of {}", Marker::Item(Kind::Space, space).text()),
        }]}});
        self.seed(
            Method::PUT,
            &format!("/spaces/{slug}/portal/editor"),
            json!({"draft": draft, "expected_revision": 0}),
        )
        .await;
        let published = self
            .seed(
                Method::POST,
                &format!("/spaces/{slug}/portal/publish"),
                json!({"expected_revision": 1, "request_id": format!("walk-portal-{slug}")}),
            )
            .await;
        let id = published["id"]
            .as_str()
            .expect("portal publication id")
            .to_owned();
        self.wait_until_done(&format!("/spaces/{slug}/portal/publications/{id}"))
            .await;
        self.portal_publications.insert(space, id);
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

    async fn seed_managed(&mut self, space: Space) {
        for kind in [Kind::ManagedDraft, Kind::ManagedLive] {
            let marker = Marker::Item(kind, space);
            let raw = format!(
                "---
title = \"{}\"
date = \"2026-01-01\"
tags = [\"{}\"]
---
Managed body {}
",
                marker.text(),
                marker.name(),
                marker.text()
            );
            let document = sakka_content::content::source_envelope::SourceEnvelope::parse(raw)
                .expect("managed source")
                .draft();
            let created = self
                .seed(
                    Method::POST,
                    &format!("/spaces/{}/post-documents", space.slug()),
                    json!({
                        "requestId": uuid::Uuid::new_v4().to_string(),
                        "draftSessionId": uuid::Uuid::new_v4().to_string(),
                        "category": CATEGORY,
                        "slug": marker.name(),
                        "document": document,
                    }),
                )
                .await;
            let id = created["postId"].as_str().expect("post id").to_owned();
            if kind == Kind::ManagedLive {
                let operation = self
                    .seed(
                        Method::POST,
                        &format!("/post-documents/{id}/publish"),
                        json!({
                            "expectedRevision": created["draftRevision"],
                            "requestId": uuid::Uuid::new_v4().to_string(),
                        }),
                    )
                    .await;
                let operation = operation["id"].as_str().expect("publication id").to_owned();
                self.wait_until_done(&format!("/post-documents/{id}/publications/{operation}"))
                    .await;
                self.managed_publications.insert(space, operation);
            }
            self.managed_posts.insert((kind, space), id);
        }
    }

    async fn seed_instance_items(&mut self) {
        sakka_db::users::set_public_contributions(&self.state.pool, self.id(Actor::Owner), true)
            .await
            .expect("public profile");
        let lib = self.state.project_dir.join("lib");
        std::fs::create_dir_all(&lib).expect("lib directory");
        std::fs::write(
            lib.join(format!("{LIB_MODULE}.typ")),
            format!(
                "// {}
#let walk() = [walk]
",
                Marker::InstanceAdmin.text()
            ),
        )
        .expect("lib module");
        self.component = self
            .call(Actor::Owner, Method::GET, "/components", None)
            .await
            .json()[0]["name"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        self.seed(
            Method::POST,
            "/admin/invitations",
            json!({
                "email": format!("{}@example.test", Marker::InstanceAdmin.name()),
                "message": Marker::InstanceAdmin.text(),
            }),
        )
        .await;
        self.seed(
            Method::POST,
            "/auth/tokens",
            json!({"name": Marker::OwnerPersonal.text(), "scope": "user"}),
        )
        .await;
        self.seed(
            Method::POST,
            "/admin/git-remotes",
            json!({
                "codename": OPERATOR_REMOTE,
                "remote_url": format!("https://git.example.test/{}.git", Marker::InstanceOperator.text()),
            }),
        )
        .await;
        let investigation = self
            .seed(
                Method::POST,
                "/admin/investigations",
                json!({
                    "url": format!(
                        "/blogs/{}/{CATEGORY}/{}/",
                        Space::Private.slug(),
                        post_slug(Kind::Published, Space::Private)
                    ),
                    "reason": "Walk report: review the reported post",
                    "expires_at": sakka_content::dates::now_seconds() + 3000,
                }),
            )
            .await;
        self.investigation = investigation["id"]
            .as_str()
            .expect("investigation id")
            .to_owned();
        self.seed(
            Method::POST,
            "/admin/pages",
            json!({"slug": INSTANCE_PAGE, "title": "Walk instance page", "template": "game-release"}),
        )
        .await;
        let editor = self
            .call(
                Actor::Owner,
                Method::GET,
                &format!("/admin/pages/{INSTANCE_PAGE}/editor"),
                None,
            )
            .await
            .json();
        let published = self
            .call(
                Actor::Owner,
                Method::POST,
                &format!("/admin/pages/{INSTANCE_PAGE}/publish"),
                Some(json!({
                    "expected_revision": editor["revision"],
                    "request_id": "walk-instance-page",
                })),
            )
            .await;
        assert!(
            published.status.is_success(),
            "instance page publish answered {}: {}",
            published.status,
            published.text()
        );
        let id = published.json()["id"]
            .as_str()
            .expect("publication id")
            .to_owned();
        self.wait_until_done(&format!("/admin/publications/{id}"))
            .await;
        self.instance_publication = Some(id);
        let sidebar = self
            .seed(
                Method::POST,
                "/admin/sidebars",
                json!({
                    "title": Marker::InstanceAdmin.text(),
                    "theme": Marker::Item(Kind::Theme, Space::Public).name(),
                }),
            )
            .await;
        self.sidebar = sidebar["slug"].as_str().expect("sidebar slug").to_owned();
        self.seed_home_portal().await;
    }

    /// Publishes a home Portal without a marker, then saves a draft that
    /// carries the instance admin marker.
    async fn seed_home_portal(&mut self) {
        let draft = |body: String| {
            json!({"document": {"version": 3, "sections": [{
                "id": "copy", "name": "Copy", "type": "text", "body": body,
            }]}})
        };
        let revision = self
            .call(Actor::Owner, Method::GET, "/admin/home/portal/editor", None)
            .await
            .json()["revision"]
            .as_i64()
            .expect("home Portal revision");
        self.seed(
            Method::PUT,
            "/admin/home/portal/editor",
            json!({"draft": draft("Walk home".into()), "expected_revision": revision}),
        )
        .await;
        let published = self
            .seed(
                Method::POST,
                "/admin/home/portal/publish",
                json!({"expected_revision": revision + 1, "request_id": "walk-home-portal"}),
            )
            .await;
        let id = published["id"]
            .as_str()
            .expect("home Portal publication id")
            .to_owned();
        self.wait_until_done(&format!("/admin/home/portal/publications/{id}"))
            .await;
        self.home_publication = id;
        self.seed(
            Method::PUT,
            "/admin/home/portal/editor",
            json!({
                "draft": draft(format!("Home draft {}", Marker::InstanceAdmin.text())),
                "expected_revision": revision + 1,
            }),
        )
        .await;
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
