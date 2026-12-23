//! Builder markup regression tests.

use super::*;

#[tokio::test]
async fn pruned_job_history_preserves_video_sources_in_built_markup() {
    let pool = sakka_db::test_support::pool().await;
    sakka_db::test_support::completed_video_after_history_prune(&pool, "clip.mov").await;
    let manifest = sakka_db::baitai_jobs::video_variant_manifest(&pool)
        .await
        .unwrap();
    let out = rewrite_video_variants(&media_html("clip.mov"), "/media", &manifest);
    assert!(out.contains("/media/.variants/clip.mov.av1.mp4"), "{out}");
    assert!(out.contains("/media/.variants/clip.mov.mp4"), "{out}");
    assert!(!out.contains("<video src="), "{out}");
    // A browser skips a source of the type `video/quicktime` without trying it.
    assert!(
        out.contains("<source src=\"/media/clip.mov\"></video>"),
        "{out}"
    );
}

#[test]
fn an_encoded_video_keeps_its_original_as_the_last_source() {
    for (file, media_type) in [
        ("clip.mp4", " type=\"video/mp4\""),
        ("Clip.WEBM", " type=\"video/webm\""),
        ("clip.mov", ""),
        ("clip.ogv", ""),
    ] {
        for av1 in [true, false] {
            let manifest = std::collections::HashMap::from([(file.to_owned(), av1)]);
            let html = format!("<video controls src=\"/media/{file}\"></video>");
            let out = rewrite_video_variants(&html, "/media", &manifest);
            assert!(out.starts_with("<video controls><source "), "{out}");
            assert_eq!(out.matches("<source ").count(), 2 + usize::from(av1));
            let last = format!("<source src=\"/media/{file}\"{media_type}></video>");
            assert!(out.ends_with(&last), "{out}");
            // The page passes this step again as a whole.
            assert_eq!(rewrite_video_variants(&out, "/media", &manifest), out);
        }
    }
}

#[test]
fn an_encoded_video_whose_name_needs_escaping_gets_its_encodes() {
    for (file, written) in [
        ("my clip.mov", "my clip.mov"),
        ("R&D.mov", "R&amp;D.mov"),
        ("news/R&D.mov", "news/R&amp;D.mov"),
        // A name that itself reads like an escaped one.
        ("R&amp;D.mov", "R&amp;amp;D.mov"),
    ] {
        let manifest = std::collections::HashMap::from([(file.to_owned(), true)]);
        let html = media_html(file);
        let out = rewrite_video_variants(&html, "/media", &manifest);
        assert_eq!(out.matches("<source ").count(), 3, "{out}");
        for format in ["av1", "mp4"] {
            let encode = sakka_content::video_paths::video_variant_path(written, format);
            assert!(
                out.contains(&format!("<source src=\"/media/{encode}\"")),
                "{out}"
            );
        }
        assert!(
            out.contains(&format!("<source src=\"/media/{written}\"></video>")),
            "{out}"
        );
    }
}

#[test]
fn video_variant_rewrite_prefers_av1_then_mp4() {
    let html = media_html("clip.mp4");
    let mut manifest = std::collections::HashMap::new();
    manifest.insert("clip.mp4".to_string(), true); // av1 was produced
    let out = rewrite_video_variants(&html, "/media", &manifest);
    assert!(
        out.contains("<source src=\"/media/.variants/clip.mp4.av1.mp4\" type='video/mp4; codecs=\"av01.0.08M.08\"'>"),
        "av1 source missing: {out}"
    );
    assert!(
        out.contains("<source src=\"/media/.variants/clip.mp4.mp4\" type=\"video/mp4\">"),
        "normalized mp4 source missing: {out}"
    );
    assert!(
        out.contains("controls"),
        "other <video> attrs must be preserved: {out}"
    );
    // AV1 must precede MP4 so the browser picks AV1 when it can.
    let av1_at = out.find("clip.mp4.av1.mp4").unwrap();
    let mp4_at = out.find(".variants/clip.mp4.mp4\"").unwrap();
    assert!(av1_at < mp4_at, "av1 <source> must come first: {out}");
}

#[test]
fn video_variant_rewrite_mp4_only_when_no_av1() {
    let html = media_html("clip.mp4");
    let mut manifest = std::collections::HashMap::new();
    manifest.insert("clip.mp4".to_string(), false); // only the normalized MP4
    let out = rewrite_video_variants(&html, "/media", &manifest);
    assert!(!out.contains("av01"), "no av1 source expected: {out}");
    assert!(
        out.contains("<source src=\"/media/.variants/clip.mp4.mp4\" type=\"video/mp4\">"),
        "normalized mp4 source missing: {out}"
    );
}

#[test]
fn video_variant_rewrite_leaves_unencoded_video_untouched() {
    let html = media_html("clip.mp4");
    let out = rewrite_video_variants(&html, "/media", &std::collections::HashMap::new());
    assert!(
        out.contains("src=\"/media/clip.mp4\""),
        "original src must be kept: {out}"
    );
    assert!(
        !out.contains("<source"),
        "no <source> for an unencoded video: {out}"
    );
}

#[test]
fn video_variant_rewrite_ignores_external_urls_and_images() {
    let ext = rewrite_video_variants(
        &media_html("https://cdn.example.com/clip.mp4"),
        "/media",
        &std::collections::HashMap::from([("clip.mp4".to_string(), true)]),
    );
    assert!(
        ext.contains("src=\"https://cdn.example.com/clip.mp4\""),
        "external URL untouched: {ext}"
    );
    assert!(
        !ext.contains("<source"),
        "no rewrite for external URL: {ext}"
    );
    // An image is never a <video> and must be left alone.
    let img = rewrite_video_variants(
        &media_html("photo.jpg"),
        "/media",
        &std::collections::HashMap::from([("photo.jpg".to_string(), true)]),
    );
    assert!(img.contains("<img"), "image stays an <img>: {img}");
    assert!(!img.contains("<source"), "no <source> for an image: {img}");
}

#[test]
fn video_variant_rewrite_handles_card_cover_video() {
    // The space-card cover video from card.html — class/poster/loop/muted must
    // survive; only the single src becomes <source> children.
    let html = r#"<span class="card-body sakka-card-body" data-face="video"><video class="card-media sakka-card-media" src="/media/cover.mp4" poster="/media/c.jpg" loop muted playsinline preload="metadata"></video></span>"#;
    let mut manifest = std::collections::HashMap::new();
    manifest.insert("cover.mp4".to_string(), true);
    let out = rewrite_video_variants(html, "/media", &manifest);
    assert!(out.contains(r#"<source src="/media/.variants/cover.mp4.av1.mp4" type='video/mp4; codecs="av01.0.08M.08"'>"#), "av1 source: {out}");
    assert!(
        out.contains(r#"<source src="/media/.variants/cover.mp4.mp4" type="video/mp4">"#),
        "mp4 source: {out}"
    );
    assert!(
        out.contains(r#"<source src="/media/cover.mp4" type="video/mp4"></video>"#),
        "the original must be the last source: {out}"
    );
    assert_eq!(out.matches("/media/cover.mp4").count(), 1, "{out}");
    assert!(
        out.contains(r#"class="card-media sakka-card-media""#),
        "class preserved: {out}"
    );
    assert!(
        out.contains(r#"poster="/media/c.jpg""#),
        "poster preserved: {out}"
    );
    assert!(
        out.contains(r#"loop muted playsinline preload="metadata""#),
        "playback attrs preserved: {out}"
    );
    assert!(
        out.contains(r#"<span class="card-body sakka-card-body" data-face="video">"#),
        "surrounding markup intact: {out}"
    );
}

#[test]
fn wikilinks_no_markers_returns_unchanged() {
    let (_tmp, graph) = graph_with_posts(&[("blog", "misc", "hello", "Hello", "= Hello")]);
    let html = "<p>No wikilinks here</p>";
    assert_eq!(resolve_wikilinks_in_html(html, &graph), html);
}

#[test]
fn wikilinks_resolves_known_slug() {
    let (_tmp, graph) = graph_with_posts(&[
        ("blog", "misc", "hello", "Hello World", "= Hello"),
        ("blog", "misc", "other", "Other Post", "= Other"),
    ]);
    let html = r#"<a href="__wikilink:hello">hello</a>"#;
    let resolved = resolve_wikilinks_in_html(html, &graph);
    assert!(resolved.contains("href=\"https://example.com/blogs/blog/misc/hello/\""));
    // Slug text should be replaced with the page title
    assert!(resolved.contains("Hello World</a>"));
}

#[test]
fn wikilinks_escape_auto_labels_after_compiler_sanitization() {
    let title = "<img src=x onerror=alert(1)> & ordinary text";
    let (_tmp, graph) = graph_with_posts(&[("blog", "misc", "hello", title, "= Hello")]);
    let html = r#"<a href="__wikilink:hello">hello</a>"#;
    let resolved = resolve_wikilinks_in_html(html, &graph);
    assert!(
        resolved.contains("&lt;img src=x onerror=alert(1)&gt; &amp; ordinary text</a>"),
        "{resolved}"
    );
    assert!(
        !resolved.contains("<img"),
        "A title must remain text: {resolved}"
    );
}

#[test]
fn wikilinks_preserves_custom_label() {
    let (_tmp, graph) = graph_with_posts(&[("blog", "misc", "hello", "Hello World", "= Hello")]);
    let html = r#"<a href="__wikilink:hello">Custom Label</a>"#;
    let resolved = resolve_wikilinks_in_html(html, &graph);
    assert!(resolved.contains("href=\"https://example.com/blogs/blog/misc/hello/\""));
    assert!(resolved.contains("Custom Label</a>"));
}

#[test]
fn wikilinks_broken_link_gets_hash_url() {
    let (_tmp, graph) = graph_with_posts(&[("blog", "misc", "hello", "Hello", "= Hello")]);
    let html = r#"<a href="__wikilink:nonexistent">nonexistent</a>"#;
    let resolved = resolve_wikilinks_in_html(html, &graph);
    assert!(resolved.contains("#broken-wikilink-nonexistent"));
}

#[test]
fn wikilinks_multiple_in_one_html() {
    let (_tmp, graph) = graph_with_posts(&[
        ("blog", "misc", "alpha", "Alpha Page", "= A"),
        ("blog", "misc", "beta", "Beta Page", "= B"),
    ]);
    let html = r#"<a href="__wikilink:alpha">alpha</a> and <a href="__wikilink:beta">beta</a>"#;
    let resolved = resolve_wikilinks_in_html(html, &graph);
    assert!(resolved.contains("Alpha Page</a>"));
    assert!(resolved.contains("Beta Page</a>"));
    assert!(resolved.contains(" and "));
}

// ── Search index proptests ─────────────────────────────────────

mod search_proptests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn search_index_output_is_valid_json(
            title in "[a-zA-Z0-9 ]{1,30}",
            slug in "[a-z0-9-]{1,20}",
        ) {
            let (_tmp, graph) = graph_with_posts(&[
                ("blog", "misc", &slug, &title, "= Hello"),
            ]);
            let json = generate_search_index(&graph);
            let parsed: Vec<serde_json::Value> = serde_json::from_str(&json)
                .expect("search index must be valid JSON");
            for entry in &parsed {
                prop_assert!(entry.get("title").is_some(), "missing title");
                prop_assert!(entry.get("url").is_some(), "missing url");
                prop_assert!(entry.get("type").is_some(), "missing type");
                prop_assert!(entry.get("category").is_some(), "missing category");
                prop_assert!(entry.get("space").is_some(), "missing space");
                prop_assert!(entry.get("tags").is_some(), "missing tags");
            }
        }

        #[test]
        fn search_index_type_is_valid(
            space_type in "(blog|wiki|notes)",
        ) {
            let tmp = tempfile::TempDir::new().unwrap();
            let space_dir = tmp.path().join("myspace");
            let cat_dir = space_dir.join("general");
            std::fs::create_dir_all(&cat_dir).unwrap();
            std::fs::write(
                space_dir.join("_space.toml"),
                format!("name = \"My Space\"\nspace_type = \"{space_type}\"\n"),
            ).unwrap();
            std::fs::write(
                cat_dir.join("_category.toml"),
                "name = \"general\"\n",
            ).unwrap();
            std::fs::write(
                cat_dir.join("post.typ"),
                "---\ntitle = \"Post\"\ndate = \"2026-01-01\"\n---\n= Post",
            ).unwrap();
            let graph = ContentGraph::load(
                tmp.path(), minimal_config(), false, None,
            ).unwrap();
            let json = generate_search_index(&graph);
            let entries: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();
            for entry in &entries {
                let t = entry["type"].as_str().unwrap();
                prop_assert!(
                    t == "blog" || t == "wiki" || t == "notes",
                    "invalid type: {}", t
                );
                prop_assert_eq!(t, space_type.as_str());
            }
        }
    }
}

#[test]
fn search_index_includes_type_and_category() {
    let (_tmp, graph) = graph_with_typed_spaces(&[
        ("myblog", "blog", "tutorials", "hello", "Hello World"),
        ("mywiki", "wiki", "guides", "install", "Install Guide"),
        ("mynotes", "notes", "general", "idea", "Random Idea"),
    ]);
    let json = generate_search_index(&graph);
    let entries: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();

    assert_eq!(entries.len(), 3);

    // Find each entry and verify type + category
    let blog_entry = entries
        .iter()
        .find(|e| e["title"] == "Hello World")
        .unwrap();
    assert_eq!(blog_entry["type"], "blog");
    assert_eq!(blog_entry["category"], "tutorials");

    let wiki_entry = entries
        .iter()
        .find(|e| e["title"] == "Install Guide")
        .unwrap();
    assert_eq!(wiki_entry["type"], "wiki");
    assert_eq!(wiki_entry["category"], "guides");

    let notes_entry = entries
        .iter()
        .find(|e| e["title"] == "Random Idea")
        .unwrap();
    assert_eq!(notes_entry["type"], "notes");
    assert_eq!(notes_entry["category"], "general");
}

#[test]
fn search_index_excludes_private_content() {
    let tmp = TempDir::new().unwrap();
    let space_dir = tmp.path().join("secret");
    let cat_dir = space_dir.join("stuff");
    fs::create_dir_all(&cat_dir).unwrap();
    fs::write(
        space_dir.join("_space.toml"),
        "name = \"Secret\"\nspace_type = \"blog\"\nvisibility = \"private\"\n",
    )
    .unwrap();
    fs::write(cat_dir.join("_category.toml"), "name = \"stuff\"\n").unwrap();
    fs::write(
        cat_dir.join("hidden.typ"),
        "---\ntitle = \"Hidden\"\ndate = \"2026-01-01\"\n---\n= Hidden",
    )
    .unwrap();
    let graph = ContentGraph::load(tmp.path(), minimal_config(), false, None).unwrap();
    let json = generate_search_index(&graph);
    let entries: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();
    assert!(
        entries.is_empty(),
        "private space content must not appear in search index"
    );
}

#[test]
fn search_index_has_correct_fields() {
    let (_tmp, graph) = graph_with_posts(&[("blog", "misc", "hello", "Hello World", "= Hello")]);
    let json = generate_search_index(&graph);
    let entries: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();
    assert_eq!(entries.len(), 1);

    let entry = &entries[0];
    assert_eq!(entry["title"], "Hello World");
    assert!(entry["url"].as_str().unwrap().contains("hello"));
    assert!(entry.get("space").is_some());
    assert!(entry.get("type").is_some());
    assert!(entry.get("category").is_some());
    assert!(entry.get("tags").is_some());
}
