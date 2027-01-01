//! Links from public documents into a private space.
//!
//! The server refuses to store such a link, and refuses to make a space
//! private while one leads into it. Rows stored before those checks can still
//! hold one, so these tests write the rows themselves.
//!
//! A build leaves the link out of the site and of the public space's export
//! files, and reports the document and the link's label. People without a role
//! in the private space can read those files and the report, so the pages, the
//! exports and the list of links must not hold its key, slug or name. The
//! tests run with a private slug the build accepts and with one that breaks
//! the identifier rule, because the build tells those two apart before it
//! reads the space's visibility.

use crate::api::posts::tests::{create_post_in_db, create_post_on_disk};
use crate::api::rbac_http_test::{create_test_user, make_state, seed_space};
use crate::builder::BuildReport;
use crate::serve::AppState;
use sakka_content::navigation::{ContentKey, private_links::PrivateSpaceLink};
use sakka_db::content_references::{self as references, ReferenceState};
use serde_json::{Value, json};
use std::sync::Arc;
use tempfile::TempDir;

/// Longer than the 96 bytes a slug may have.
const LONG_SLUG_LEN: usize = 135;
const VALID_SLUG: &str = "vault-7f3a";
/// The private space's name, which no label in these documents repeats.
const PRIVATE_NAME: &str = "Quiet archive";

fn long_slug() -> String {
    "s".repeat(LONG_SLUG_LEN)
}

/// A public space `news` with the post `kept`, and a private space with the
/// post `secret`.
struct Site {
    directory: TempDir,
    state: Arc<AppState>,
    private_slug: String,
    private_key: ContentKey,
    secret_key: ContentKey,
    news_key: ContentKey,
    kept_key: ContentKey,
}

impl Site {
    async fn new(private_slug: &str) -> Self {
        let directory = TempDir::new().expect("project directory");
        let project = directory.path();
        let state = make_state(project).await;
        crate::commands::restore_default_theme(project).expect("default theme");
        seed_space(&state.pool, project, "news", "public").await;
        let (author, _) =
            create_test_user(&state.pool, "menu-author", sakka_db::users::Role::User).await;
        create_post_on_disk(project, "news", "general", "kept");
        create_post_in_db(&state.pool, "news", "general", "kept", author).await;

        // Stored as a row and a folder only, the way a space stored before
        // the slug rule existed is.
        sqlx::query(sakka_db::sq(
            "INSERT INTO spaces(slug,name,visibility) VALUES($1,$2,'private')",
        ))
        .bind(private_slug)
        .bind(PRIVATE_NAME)
        .execute(&state.pool)
        .await
        .expect("private space row");
        let folder = project.join("content").join(private_slug);
        std::fs::create_dir_all(&folder).expect("space folder");
        std::fs::write(
            folder.join("_space.toml"),
            format!("name = \"{PRIVATE_NAME}\"\nspace_type = \"blog\"\n"),
        )
        .expect("space config");
        create_post_on_disk(project, private_slug, "general", "secret");
        create_post_in_db(&state.pool, private_slug, "general", "secret", author).await;
        references::backfill(&state.pool).await.expect("references");

        Self {
            private_key: space_key(&state, private_slug).await,
            secret_key: post_key(&state, private_slug, "secret").await,
            news_key: space_key(&state, "news").await,
            kept_key: post_key(&state, "news", "kept").await,
            private_slug: private_slug.into(),
            directory,
            state,
        }
    }

    /// Run one build. Gives its report as the API returns it, after checking
    /// that the lines for the server log do not name the private space.
    async fn build(&self) -> Result<Value, String> {
        let report = self
            .state
            .build_queue
            .build()
            .await
            .map_err(|error| format!("{error:#}"))?;
        for line in report.summaries() {
            self.assert_names_nothing_private("the log line", &line);
        }
        Ok(serde_json::to_value(report).expect("the report serializes"))
    }

    async fn execute(&self, query: &str, values: &[&str]) {
        let query = sakka_db::sq(query);
        let mut query = sqlx::query(query);
        for value in values {
            query = query.bind(*value);
        }
        query.execute(&self.state.pool).await.expect("stored row");
    }

    async fn stored(&self, query: &str) -> String {
        sqlx::query_scalar(sakka_db::sq(query))
            .fetch_one(&self.state.pool)
            .await
            .expect("stored document")
    }

    fn file(&self, path: &str) -> String {
        std::fs::read_to_string(self.directory.path().join("content/news").join(path))
            .unwrap_or_else(|error| panic!("content/news/{path}: {error}"))
    }

    /// The published page whose path ends with `suffix`.
    fn page(&self, suffix: &str) -> String {
        let site = crate::publication::Snapshot::open(&self.directory.path().join("public"))
            .expect("the published site");
        let page = walkdir::WalkDir::new(site.path())
            .into_iter()
            .map(|entry| entry.expect("site entry").into_path())
            .find(|path| {
                path.strip_prefix(site.path())
                    .is_ok_and(|path| path.to_string_lossy().replace('\\', "/") == suffix)
            })
            .unwrap_or_else(|| panic!("the site has no {suffix}"));
        std::fs::read_to_string(page).expect("page text")
    }

    /// Make the base theme show shared sidebars, which no bundled theme does.
    fn show_sidebars(&self) {
        let theme = self.directory.path().join("themes/vanilla-base");
        let change = |file: &str, from: &str, to: &str| {
            let text = std::fs::read_to_string(theme.join(file)).expect("theme file");
            assert!(text.contains(from), "{file} has no {from}");
            std::fs::write(theme.join(file), text.replacen(from, to, 1)).expect("theme file");
        };
        change(
            "theme.toml",
            "[editable]",
            "[regions]\nsidebar = true\n\n[editable]",
        );
        for file in ["post.html", "section_page.html"] {
            change(
                file,
                "{% block content %}",
                "{% block content %}{{ shared_sidebar | default(value='') | safe }}",
            );
        }
    }

    /// Assert that `text` holds nothing that identifies the private space.
    fn assert_names_nothing_private(&self, what: &str, text: &str) {
        for (detail, value) in [
            ("the private space's key", self.private_key.as_str()),
            ("the private space's slug", self.private_slug.as_str()),
            ("the private space's name", PRIVATE_NAME),
            ("the private post's key", self.secret_key.as_str()),
        ] {
            assert!(!text.contains(value), "{what} holds {detail}: {text}");
        }
    }

    fn private_portal(&self) -> Value {
        json!({"kind": "portal", "scope": {"kind": "space", "key": self.private_key}})
    }
    fn private_post(&self) -> Value {
        json!({"kind": "post", "scope": {"kind": "space", "key": self.private_key}, "key": self.secret_key})
    }
    fn kept_post(&self) -> Value {
        json!({"kind": "post", "scope": {"kind": "space", "key": self.news_key}, "key": self.kept_key})
    }

    /// A document with a private and a public link in its text and in its
    /// buttons. `name` tells the documents' labels apart.
    fn document(&self, name: &str) -> Value {
        json!({"version": 3, "sections": [
            {"id": "intro", "name": "Intro", "type": "text",
             "body": format!(
                "<p>Read <a href=\"#sakka-link-hidden\">{name} <b>notes</b></a> or <a href=\"#sakka-link-open\">{name} story</a></p>"
             ),
             "links": {
                "hidden": {"target": self.private_portal()},
                "open": {"target": self.kept_post()},
             }},
            {"id": "more", "name": "More", "type": "buttons", "items": [
                {"label": format!("{name} secret"), "target": self.private_post()},
                {"label": format!("{name} kept"), "target": self.kept_post()},
            ]},
        ]})
    }
}

async fn post_key(state: &AppState, space: &str, slug: &str) -> ContentKey {
    references::owned(
        &state.pool,
        "post",
        space,
        "general",
        slug,
        ReferenceState::Active,
    )
    .await
    .expect("post reference")
    .unwrap_or_else(|| panic!("{space}/general/{slug} has a reference"))
    .key
    .try_into()
    .expect("post key")
}

async fn space_key(state: &AppState, space: &str) -> ContentKey {
    references::at_address(&state.pool, "space", "", "", space)
        .await
        .expect("space reference")
        .unwrap_or_else(|| panic!("space {space} has a reference"))
        .key
        .try_into()
        .expect("space key")
}

const KEPT_PAGE: &str = "blogs/news/general/kept/index.html";

#[tokio::test]
async fn a_menu_link_into_a_private_space_is_left_out_of_site_and_export() {
    menu_link_is_left_out(VALID_SLUG).await;
}

#[tokio::test]
async fn a_menu_link_into_a_private_space_with_an_invalid_slug_is_left_out_of_site_and_export() {
    menu_link_is_left_out(&long_slug()).await;
}

async fn menu_link_is_left_out(slug: &str) {
    let site = Site::new(slug).await;
    let menu = json!({"version": 1, "menus": {"header": [
        {"id": "kept", "label": "Kept story", "target": site.kept_post()},
        {"id": "secret", "label": "Secret story", "target": site.private_post()},
        {"id": "vault", "label": "Vault", "target": site.private_portal()},
    ]}})
    .to_string();
    site.execute(
        "INSERT INTO space_navigation(space_slug,draft_json,revision,published_json,published_revision) VALUES('news',$1,1,$1,1)",
        &[&menu],
    )
    .await;

    let report = site
        .build()
        .await
        .unwrap_or_else(|error| panic!("the site builds (slug {slug}): {error}"));

    let page = site.page(KEPT_PAGE);
    assert!(page.contains("Kept story"), "the menu is drawn: {page}");
    for label in ["Secret story", "Vault"] {
        assert!(!page.contains(label), "the page shows {label}: {page}");
    }
    site.assert_names_nothing_private("the page", &page);

    let export = site.file("_navigation.json");
    assert!(export.contains("Kept story"), "{export}");
    for label in ["Secret story", "Vault"] {
        assert!(!export.contains(label), "the export has {label}: {export}");
    }
    site.assert_names_nothing_private("the menu export", &export);

    assert_eq!(
        report["links_to_private_spaces"],
        json!([
            {"document": "header menu of news", "label": "Secret story"},
            {"document": "header menu of news", "label": "Vault"},
        ]),
        "{report}"
    );
    site.assert_names_nothing_private("the build report", &report.to_string());

    assert_eq!(
        site.stored("SELECT published_json FROM space_navigation WHERE space_slug='news'")
            .await,
        menu,
        "the stored menu keeps its links"
    );
}

#[tokio::test]
async fn a_left_out_menu_link_returns_when_its_space_becomes_public() {
    let site = Site::new(VALID_SLUG).await;
    let menu = json!({"version": 1, "menus": {"header": [
        {"id": "secret", "label": "Secret story", "target": site.private_post()},
    ]}})
    .to_string();
    site.execute(
        "INSERT INTO space_navigation(space_slug,draft_json,revision,published_json,published_revision) VALUES('news',$1,1,$1,1)",
        &[&menu],
    )
    .await;
    site.build().await.expect("the site builds");
    assert!(!site.page(KEPT_PAGE).contains("Secret story"));

    site.execute(
        "UPDATE spaces SET visibility='public' WHERE slug=$1",
        &[VALID_SLUG],
    )
    .await;
    let report = site.build().await.expect("the site builds");
    assert!(site.page(KEPT_PAGE).contains("Secret story"));
    assert!(site.file("_navigation.json").contains("Secret story"));
    assert_eq!(report["links_to_private_spaces"], json!([]));
}

#[tokio::test]
async fn links_into_a_private_space_are_left_out_of_every_kind_of_page() {
    page_links_are_left_out(VALID_SLUG).await;
}

#[tokio::test]
async fn links_into_a_private_space_with_an_invalid_slug_are_left_out_of_every_kind_of_page() {
    page_links_are_left_out(&long_slug()).await;
}

async fn page_links_are_left_out(slug: &str) {
    let site = Site::new(slug).await;
    site.show_sidebars();
    let portal = json!({"document": site.document("Portal")}).to_string();
    site.execute(
        "INSERT INTO space_portals(space_slug,draft_json,revision,published_json,published_revision) VALUES('news',$1,1,$1,1)",
        &[&portal],
    )
    .await;
    let page_key = {
        let mut connection = site.state.pool.acquire().await.expect("connection");
        references::ensure(&mut connection, "page", site.news_key.as_str(), "", "about")
            .await
            .expect("page reference")
            .key
    };
    let page =
        json!({"title": "About", "slug": "about", "document": site.document("About")}).to_string();
    site.execute(
        "INSERT INTO space_pages(page_key,space_slug,draft_slug,draft_title,draft_json,revision,published_slug,published_title,published_json,published_revision) VALUES($1,'news','about','About',$2,1,'about','About',$2,1)",
        &[&page_key, &page],
    )
    .await;
    let home = json!({"document": site.document("Home")}).to_string();
    site.execute("DELETE FROM home_portal", &[]).await;
    site.execute(
        "INSERT INTO home_portal(id,draft_json,revision,published_json,published_revision) VALUES(1,$1,1,$1,1)",
        &[&home],
    )
    .await;
    let contact =
        json!({"title": "Contact", "document": site.document("Contact"), "in_nav": false});
    let contact = serde_json::from_value(contact).expect("page draft");
    sakka_db::page_drafts::create(&site.state.pool, "contact", &contact, "blank-sections")
        .await
        .expect("page draft");
    sakka_db::page_drafts::promote(&site.state.pool, "contact", 0)
        .await
        .expect("published page");
    let mut sidebar = site.document("Sidebar");
    sidebar["theme"] = "vanilla-base".into();
    let sidebar = json!({"title": "Links", "document": sidebar, "targets": [
        {"kind": "space", "slug": "news"}
    ]})
    .to_string();
    site.execute(
        "INSERT INTO sidebars(slug,draft_json,revision,published_json,published_revision) VALUES('links',$1,1,$1,1)",
        &[&sidebar],
    )
    .await;

    let report = site
        .build()
        .await
        .unwrap_or_else(|error| panic!("the site builds (slug {slug}): {error}"));

    for (name, path) in [
        ("Portal", "blogs/news/index.html"),
        ("About", "blogs/news/about/index.html"),
        ("Home", "index.html"),
        ("Contact", "contact/index.html"),
        ("Sidebar", KEPT_PAGE),
    ] {
        let html = site.page(path);
        for shown in [
            format!("{name} <b>notes</b>"),
            format!("{name} story"),
            format!("{name} kept"),
        ] {
            assert!(html.contains(&shown), "{path} lacks {shown:?}: {html}");
        }
        assert!(
            !html.contains(&format!("{name} secret")),
            "{path} has the button into the private space: {html}"
        );
        assert!(
            !html.contains("#sakka-link-"),
            "{path} has an unresolved link: {html}"
        );
        site.assert_names_nothing_private(path, &html);
    }

    for (name, path) in [
        ("Portal", "_portal.json".to_owned()),
        ("About", format!("_pages/{page_key}.json")),
    ] {
        let export = site.file(&path);
        for kept in [format!("{name} kept"), format!("{name} <b>notes</b>")] {
            assert!(export.contains(&kept), "{path} lacks {kept:?}: {export}");
        }
        assert!(!export.contains(&format!("{name} secret")), "{export}");
        site.assert_names_nothing_private(&path, &export);
    }

    let left_out = |document: &str, name: &str| {
        [
            json!({"document": document, "label": format!("{name} notes")}),
            json!({"document": document, "label": format!("{name} secret")}),
        ]
    };
    let expected: Vec<Value> = [
        ("Portal of news", "Portal"),
        ("page news/about", "About"),
        ("home page", "Home"),
        ("page contact", "Contact"),
        ("sidebar links", "Sidebar"),
    ]
    .into_iter()
    .flat_map(|(document, name)| left_out(document, name))
    .collect();
    assert_eq!(
        report["links_to_private_spaces"],
        Value::from(expected),
        "{report}"
    );
    site.assert_names_nothing_private("the build report", &report.to_string());

    for (query, stored) in [
        ("SELECT published_json FROM space_portals", &portal),
        ("SELECT published_json FROM space_pages", &page),
    ] {
        assert_eq!(&site.stored(query).await, stored, "{query}");
    }
}

/// Nothing refuses a list of a private space's posts, and it has always been
/// empty on the site.
#[tokio::test]
async fn a_list_of_a_private_spaces_posts_is_exported_without_its_address() {
    let site = Site::new(VALID_SLUG).await;
    let portal = json!({"document": {"version": 3, "sections": [
        {"id": "whole", "name": "Whole", "type": "posts", "title": "Latest notes",
         "space": VALID_SLUG, "category": "general"},
        {"id": "picked", "name": "Picked", "type": "posts", "title": "Picked notes",
         "source": "featured", "slugs": [format!("{VALID_SLUG}/general/secret"), "news/general/kept"]},
    ]}})
    .to_string();
    site.execute(
        "INSERT INTO space_portals(space_slug,draft_json,revision,published_json,published_revision) VALUES('news',$1,1,$1,1)",
        &[&portal],
    )
    .await;

    let report = site.build().await.expect("the site builds");

    let page = site.page("blogs/news/index.html");
    let (whole, picked) = page
        .split_once("Latest notes")
        .and_then(|(_, rest)| rest.split_once("Picked notes"))
        .unwrap_or_else(|| panic!("both lists are drawn: {page}"));
    assert!(!whole.contains("/general/kept/"), "{whole}");
    assert!(picked.contains("/general/kept/"), "{picked}");
    site.assert_names_nothing_private("the page", &page);
    let export = site.file("_portal.json");
    assert!(export.contains("news/general/kept"), "{export}");
    site.assert_names_nothing_private("the Portal export", &export);
    assert_eq!(
        report["links_to_private_spaces"],
        json!([
            {"document": "Portal of news", "label": "Latest notes"},
            {"document": "Portal of news", "label": "Picked notes"},
        ]),
        "{report}"
    );
    assert_eq!(
        site.stored("SELECT published_json FROM space_portals")
            .await,
        portal
    );
}

/// A page outside every space's folder is public, also when it belongs to a
/// private space.
#[tokio::test]
async fn a_page_that_belongs_to_a_private_space_is_built_without_links_into_it() {
    let site = Site::new(VALID_SLUG).await;
    site.show_sidebars();
    let draft = json!({"title": "Contact", "in_nav": false, "document": {
    "version": 3, "theme": "vanilla-base", "space": VALID_SLUG, "sections": [
        {"id": "more", "name": "More", "type": "buttons", "items": [
            {"label": "Front page", "target": {"kind": "portal", "scope": {"kind": "this_space"}}},
            {"label": "Kept story", "target": site.kept_post()},
        ]},
    ]}});
    let draft = serde_json::from_value(draft).expect("page draft");
    sakka_db::page_drafts::create(&site.state.pool, "contact", &draft, "blank-sections")
        .await
        .expect("page draft");
    sakka_db::page_drafts::promote(&site.state.pool, "contact", 0)
        .await
        .expect("published page");
    // "This space" in a sidebar is the space of the page it is on.
    let sidebar = json!({"title": "Links", "document": {
    "version": 3, "theme": "vanilla-base", "sections": [
        {"id": "aside", "name": "Aside", "type": "buttons", "items": [
            {"label": "Aside front page",
             "target": {"kind": "portal", "scope": {"kind": "this_space"}}},
            {"label": "Aside story", "target": site.kept_post()},
        ]},
    ]}, "targets": [{"kind": "page", "slug": "contact"}]})
    .to_string();
    site.execute(
        "INSERT INTO sidebars(slug,draft_json,revision,published_json,published_revision) VALUES('links',$1,1,$1,1)",
        &[&sidebar],
    )
    .await;

    let report = site.build().await.expect("the site builds");

    let page = site.page("contact/index.html");
    assert!(page.contains("Aside story"), "{page}");
    assert!(!page.contains("Aside front page"), "{page}");
    assert!(page.contains("Kept story"), "{page}");
    assert!(!page.contains("Front page"), "{page}");
    site.assert_names_nothing_private("the page", &page);
    assert_eq!(
        report["links_to_private_spaces"],
        json!([
            {"document": "page contact", "label": "Front page"},
            {"document": "sidebar links", "label": "Aside front page"},
        ]),
        "{report}"
    );
}

#[test]
fn the_summary_names_the_first_private_links_and_counts_the_rest() {
    let link = |document: &str, label: &str| PrivateSpaceLink {
        document: document.into(),
        label: label.into(),
    };
    let mut report = BuildReport::default();
    assert_eq!(report.private_links_summary(), None);
    report.links_to_private_spaces = vec![link("header menu of news", "Vault")];
    assert_eq!(
        report.private_links_summary().as_deref(),
        Some(
            "1 link or post list leads into a private space; that part is not on the site: \
             \"Vault\" in header menu of news. Remove it or make the space public."
        )
    );
    report.links_to_private_spaces = vec![
        link("header menu of news", "Vault"),
        link("Portal of news", "line\nbreak"),
        link("page news/about", "Plans"),
        link("home page", "More"),
    ];
    assert_eq!(
        report.private_links_summary().as_deref(),
        Some(
            "4 links or post lists lead into private spaces; those parts are not on the site: \
             \"Vault\" in header menu of news, \"line\\nbreak\" in Portal of news, \
             \"Plans\" in page news/about (and 1 more). \
             Remove them or make the spaces public."
        )
    );
    report.links_to_left_out = vec!["a/b/one".into()];
    assert_eq!(report.summaries().count(), 2);
}
