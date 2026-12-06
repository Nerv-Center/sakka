//! Shared fixtures for builder regression tests.

use crate::builder::assets::copy_dir_recursive;
use crate::builder::assets::copy_theme_static_assets;
use crate::builder::assets::inject_theme_identity;
use crate::builder::assets::minify_css_file;
use crate::builder::assets::minify_js_file;
use crate::builder::assets::refresh_appended_static_variants;
use crate::builder::assets::strip_js_comments;
use crate::builder::assets::write_precompressed_variants;
use crate::builder::enrichment::inject_script_into_all_html;
use crate::builder::enrichment::merge_component_cfg;
use crate::builder::enrichment::resolve_space_theme;
use crate::builder::enrichment::resolve_structure_by_theme;
use crate::builder::markup::generate_search_index;
use crate::builder::markup::resolve_wikilinks_in_html;
use crate::builder::markup::rewrite_video_variants;
use crate::builder::render::render_into as build;
use sakka_content::compiler::typst_compiler::compile_typst;
use sakka_content::config::SiteConfig;
use sakka_content::content::graph::ContentGraph;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use tempfile::TempDir;

mod assets;
mod base_url;
mod cache_retention;
mod content;
mod home;
mod markup;
mod owned_pages;
mod recovery;
mod section_pages;
mod snippets;
mod stylesheet_order;
mod tags;
mod theme_sheets;
mod themes;
mod visibility;

/// Compile `#media(src)` to the real `<video>`/`<img>` HTML the builder sees.
fn media_html(src: &str) -> String {
    let source = format!("#import \"sakka.typ\": media\n#media(\"{src}\")\n");
    compile_typst(&source, &[], "", "/media").unwrap()
}

// ── Full build pipeline: a broken theme must not kill the whole build ──

/// Writes a minimal but real project: a working `vanilla-base` (restored
/// from the embedded scaffold, exactly as a real project has it), plus a
/// second theme whose one template is unparseable Tera syntax, and one
/// space assigned to that broken theme.
fn broken_theme_project(tmp: &TempDir) {
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"https://example.com\"\n",
    )
    .unwrap();

    // A real, working default theme — the same file set a production
    // site has, restored from the binary's embedded scaffold.
    crate::commands::restore_default_theme(tmp.path()).unwrap();

    // An extra theme whose template fails to parse: a filter Tera doesn't
    // know, rejected while adding the raw template — the class of
    // failure a Tera version bump can trigger in a pre-existing theme
    // clone (e.g. a filter removed between majors, same as the removed
    // `slice` filter this workspace's own Tera 1 -> 2 bump hit).
    let broken = tmp.path().join("themes").join("broken");
    fs::create_dir_all(&broken).unwrap();
    fs::write(broken.join("page.html"), "<p>{{ 1 | no_such_filter }}</p>").unwrap();

    // A space assigned to the broken theme.
    let space_dir = tmp.path().join("content").join("kernel").join("notes");
    fs::create_dir_all(&space_dir).unwrap();
    fs::write(
        tmp.path()
            .join("content")
            .join("kernel")
            .join("_space.toml"),
        "name = \"Kernel\"\ntheme = \"broken\"\n",
    )
    .unwrap();
    fs::write(
        space_dir.join("hello.typ"),
        "---\ntitle = \"Hello\"\ndate = \"2026-01-01\"\n---\n= Hello",
    )
    .unwrap();
}

pub(in crate::builder) fn minimal_config() -> SiteConfig {
    SiteConfig {
        title: "Test".into(),
        base_url: "https://example.com".into(),
        description: None,
        default_theme: None,
        homepage_theme: None,
        api_token_hash: None,
        setup_token_hash: None,
        instance_host: None,
        trusted_proxies: Vec::new(),
        posts_per_page: None,
        locale: None,
        date_format: None,
        headers: Default::default(),
        git: Default::default(),
        media: Default::default(),
        hooks: Default::default(),
        editor: Default::default(),
        default_license: None,
        default_visibility: None,
        icon: None,
        oidc: vec![],
        footer_text: None,
        admin_bar_style: None,
        show_license_footer: true,
        show_license_badge: true,
        nav_links: vec![],
        nav_pages: vec![],
        logo_url: String::new(),
        logo_position: String::new(),
        logo_size: String::new(),
        show_title: true,
        snippets: vec![],
        security: Default::default(),
        monitoring: Default::default(),
        server: Default::default(),
    }
}

/// Build a ContentGraph from a temp directory with the given posts.
/// Each post is (space_slug, category_slug, file_stem, title, body).
fn graph_with_posts(posts: &[(&str, &str, &str, &str, &str)]) -> (TempDir, ContentGraph) {
    let tmp = TempDir::new().unwrap();
    for (space, cat, stem, title, body) in posts {
        let dir = tmp.path().join(space).join(cat);
        fs::create_dir_all(&dir).unwrap();
        let content = format!("---\ntitle = \"{title}\"\ndate = \"2026-01-01\"\n---\n{body}");
        fs::write(dir.join(format!("{stem}.typ")), content).unwrap();
    }
    let graph = ContentGraph::load(tmp.path(), minimal_config(), false, None).unwrap();
    (tmp, graph)
}

/// Build a ContentGraph with posts that have distinct dates.
/// Each post is (space, category, stem, title, date "YYYY-MM-DD").
fn graph_with_dated_posts(posts: &[(&str, &str, &str, &str, &str)]) -> (TempDir, ContentGraph) {
    let tmp = TempDir::new().unwrap();
    for (space, cat, stem, title, date) in posts {
        let dir = tmp.path().join(space).join(cat);
        fs::create_dir_all(&dir).unwrap();
        let content = format!("---\ntitle = \"{title}\"\ndate = \"{date}\"\n---\n= {title}");
        fs::write(dir.join(format!("{stem}.typ")), content).unwrap();
    }
    let graph = ContentGraph::load(tmp.path(), minimal_config(), false, None).unwrap();
    (tmp, graph)
}

// ── Search index ────────────────────────────────────────────────

/// Build a ContentGraph with spaces of specific types.
/// Each entry is (space_slug, space_type, category_slug, file_stem, title).
fn graph_with_typed_spaces(entries: &[(&str, &str, &str, &str, &str)]) -> (TempDir, ContentGraph) {
    let tmp = TempDir::new().unwrap();
    for (space, space_type, cat, stem, title) in entries {
        let space_dir = tmp.path().join(space);
        let cat_dir = space_dir.join(cat);
        fs::create_dir_all(&cat_dir).unwrap();
        // Write _space.toml with space_type
        let space_toml = format!("name = \"{space}\"\nspace_type = \"{space_type}\"\n");
        fs::write(space_dir.join("_space.toml"), &space_toml).unwrap();
        // Write _category.toml
        fs::write(
            cat_dir.join("_category.toml"),
            format!("name = \"{cat}\"\n"),
        )
        .unwrap();
        // Write content file
        let content = format!("---\ntitle = \"{title}\"\ndate = \"2026-01-01\"\n---\n= {title}");
        fs::write(cat_dir.join(format!("{stem}.typ")), content).unwrap();
    }
    let graph = ContentGraph::load(tmp.path(), minimal_config(), false, None).unwrap();
    (tmp, graph)
}

// ── inject_theme_identity ────────────────────────────────────────────
//
// Helper: build a minimal themes/ dir with a single non-inheriting theme
// containing a tokens.json, write a stub style.css, call inject_theme_identity.
fn setup_base_only_theme(
    tmp: &TempDir,
    tokens_json: &str,
    initial_css: &str,
) -> (PathBuf, PathBuf) {
    let themes_dir = tmp.path().join("themes");
    let theme_dir = themes_dir.join("mybase");
    fs::create_dir_all(&theme_dir).unwrap();
    fs::write(theme_dir.join("tokens.json"), tokens_json).unwrap();

    let out_dir = tmp.path().join("out");
    fs::create_dir_all(&out_dir).unwrap();
    fs::write(out_dir.join("style.css"), initial_css).unwrap();

    (themes_dir, out_dir)
}

// ── copy_theme_static_assets ─────────────────────────────────────────

/// Write a theme with a `static/style.css` carrying `marker` so the test can
/// assert the copied output came from this theme.
fn write_theme_with_static(themes_dir: &Path, name: &str, marker: &str) {
    let static_dir = themes_dir.join(name).join("static");
    fs::create_dir_all(&static_dir).unwrap();
    fs::write(static_dir.join("style.css"), marker).unwrap();
}

// ── resolve_structure_by_theme ───────────────────────────────────────

/// Write a theme whose `[structure]` declares a default-on `chrome` toggle
/// and a default-on `scanlines` toggle, with the given `name`.
#[cfg(feature = "serve")]
fn write_theme_with_structure(themes_dir: &Path, name: &str) {
    let dir = themes_dir.join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("theme.toml"),
        r##"name = "Structured"

[structure]
"chrome" = { control = "toggle", default = "on" }
"scanlines" = { control = "toggle", default = "on" }
"##,
    )
    .unwrap();
}

mod publication;

#[test]
fn generated_fonts_preserve_leading_css_imports() {
    let tmp = TempDir::new().unwrap();
    fs::create_dir(tmp.path().join("fonts")).unwrap();
    fs::write(tmp.path().join("fonts/example.woff2"), b"fixture").unwrap();
    fs::write(tmp.path().join("style.css"), "@layer theme;\n@import url(\"interactions.css\") layer(theme);\n@layer theme { body {color:red} }").unwrap();
    crate::builder::assets::inject_font_faces(tmp.path()).unwrap();
    let css = fs::read_to_string(tmp.path().join("style.css")).unwrap();
    assert!(
        css.find("@import").unwrap() < css.find("@font-face").unwrap(),
        "imports must precede font-face rules"
    );
}
