//! Seeding of a walk world: posts, media, themes, space pages, navigation,
//! Portals, managed posts and instance-wide items, each carrying the
//! markers the checks search for.

use super::{
    CATEGORY, INSTANCE_PAGE, INVESTIGATION_GRANT_SECONDS, LIB_MODULE, OPERATOR_REMOTE, World,
    media_name, post_slug,
};
use crate::api::read_access_walk::markers::{Actor, Kind, Marker, Space};
use axum::http::Method;
use serde_json::{Value, json};

impl World {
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

    pub(super) async fn seed_space_content(&mut self, space: Space) {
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

    pub(super) async fn seed_instance_items(&mut self) {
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
                    "expires_at":
                        sakka_content::dates::now_seconds() + INVESTIGATION_GRANT_SECONDS,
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
        self.seed_tag_lists().await;
    }

    /// Seeds an instance tag list offered to and added by every space, and a
    /// list of each space's own named with the space's text marker, each
    /// with one tag.
    async fn seed_tag_lists(&mut self) {
        let instance = self
            .seed(
                Method::POST,
                "/admin/tag-lists",
                json!({"name": "Walk list"}),
            )
            .await["id"]
            .as_i64()
            .expect("instance tag list id");
        let tag = self.seed_tag("/admin/tag-lists", instance).await;
        self.tag_lists.insert(None, (instance, tag));
        for space in Space::ALL {
            let slug = space.slug();
            let prefix = format!("/settings/space/{slug}/tag-lists");
            self.seed(
                Method::POST,
                &format!("/admin/tag-lists/{instance}/offers/{slug}"),
                json!({}),
            )
            .await;
            self.seed(
                Method::POST,
                &format!("{prefix}/{instance}/attachment"),
                json!({}),
            )
            .await;
            let own = self
                .seed(
                    Method::POST,
                    &prefix,
                    json!({"name": Marker::Item(Kind::Space, space).text()}),
                )
                .await["id"]
                .as_i64()
                .expect("space tag list id");
            let tag = self.seed_tag(&prefix, own).await;
            self.tag_lists.insert(Some(space), (own, tag));
        }
    }

    /// Creates a tag of `list`'s first kind through the editor under
    /// `prefix`.
    async fn seed_tag(&self, prefix: &str, list: i64) -> i64 {
        let editor = self
            .call(Actor::Owner, Method::GET, &format!("{prefix}/{list}"), None)
            .await
            .json();
        let kind = editor["kinds"][0]["id"].as_i64().expect("General kind id");
        self.seed(
            Method::POST,
            &format!("{prefix}/{list}/tags"),
            json!({"name": "walk tag", "kind": kind}),
        )
        .await["id"]
            .as_i64()
            .expect("tag id")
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
