//! Managed graph inputs remain independent of mutable exports and unsaved drafts.
use super::*;
use crate::content::{
    published_inputs::{PostLocation, PublishedInputOverlay, PublishedPostInput},
    source_envelope::SourceEnvelope,
};
const A: &str = "---\ntitle = \"Public A\"\ndate = \"2026-10-27\"\n---\nCaptured A";
const B: &str = "---\ntitle = \"Private B\"\ndate = \"2026-10-27\"\n---\nPRIVATE B";
fn location() -> PostLocation {
    PostLocation {
        space: "news".into(),
        category: "general".into(),
        slug: "frozen".into(),
    }
}
fn fixture() -> (tempfile::TempDir, SiteConfig, PreloadedConfig) {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"\"\n",
    )
    .unwrap();
    let config = SiteConfig::load(tmp.path()).unwrap();
    let input = PublishedPostInput::new(
        "11111111-1111-4111-8111-111111111111".into(),
        "1".into(),
        location(),
        SourceEnvelope::parse(A.into()).unwrap(),
    )
    .unwrap();
    let pre = PreloadedConfig {
        spaces: HashMap::new(),
        categories: HashMap::new(),
        structure_by_theme: HashMap::new(),
        refused_schedules: Default::default(),
        post_inputs: Some(Arc::new(PublishedInputOverlay {
            suppressed: std::collections::BTreeSet::from([location()]),
            posts: vec![input],
        })),
    };
    (tmp, config, pre)
}
fn write_file(tmp: &Path, raw: &str) {
    let folder = tmp.join("content/news/general");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("frozen.typ"), raw).unwrap();
}
#[test]
fn managed_graph_uses_captured_source_instead_of_later_file() {
    let (tmp, config, pre) = fixture();
    write_file(tmp.path(), B);
    for include_drafts in [false, true] {
        let graph = ContentGraph::load(
            &tmp.path().join("content"),
            config.clone(),
            include_drafts,
            Some(&pre),
        )
        .unwrap();
        assert_eq!(graph.all_content().len(), 1);
        let id = graph.all_content()[0].0;
        assert_eq!(graph.content(id).frontmatter.title, "Public A");
        assert_eq!(graph.content(id).typst_body, "Captured A");
        assert_eq!(graph.captured_input(id).unwrap().envelope.raw(), A);
    }
}
#[test]
fn managed_graph_never_parses_a_tampered_export() {
    let (tmp, config, pre) = fixture();
    write_file(tmp.path(), "---\ntitle = [invalid\n---\nSECRET");
    let graph = ContentGraph::load(&tmp.path().join("content"), config, false, Some(&pre)).unwrap();
    assert_eq!(graph.all_content().len(), 1);
    assert_eq!(
        graph.content(graph.all_content()[0].0).frontmatter.title,
        "Public A"
    );
}
#[test]
fn managed_graph_can_publish_without_creating_source_directories() {
    let (tmp, config, pre) = fixture();
    let graph = ContentGraph::load(&tmp.path().join("content"), config, false, Some(&pre)).unwrap();
    assert_eq!(graph.all_content().len(), 1);
    assert!(!tmp.path().join("content/news/general/frozen.typ").exists());
}
#[test]
fn managed_graph_unpublished_route_suppresses_a_stray_export() {
    let (tmp, config, mut pre) = fixture();
    write_file(tmp.path(), B);
    Arc::make_mut(pre.post_inputs.as_mut().unwrap())
        .posts
        .clear();
    let graph = ContentGraph::load(&tmp.path().join("content"), config, false, Some(&pre)).unwrap();
    assert!(graph.all_content().is_empty());
}

#[cfg(windows)]
#[test]
fn managed_graph_suppresses_filesystem_case_aliases() {
    let (tmp, config, pre) = fixture();
    write_file(tmp.path(), B);
    std::fs::rename(
        tmp.path().join("content/news/general/frozen.typ"),
        tmp.path().join("content/news/general/FROZEN.typ"),
    )
    .unwrap();
    let graph = ContentGraph::load(&tmp.path().join("content"), config, false, Some(&pre)).unwrap();
    assert_eq!(graph.all_content().len(), 1);
    assert_eq!(
        graph.content(graph.all_content()[0].0).frontmatter.title,
        "Public A"
    );
}
#[test]
fn managed_graph_cache_changes_only_with_selected_frozen_inputs() {
    let (tmp, config, mut pre) = fixture();
    write_file(tmp.path(), B);
    let first = ContentGraph::load_cached(tmp.path(), config.clone(), false, Some(&pre)).unwrap();
    let again = ContentGraph::load_cached(tmp.path(), config.clone(), false, Some(&pre)).unwrap();
    assert!(Arc::ptr_eq(&first, &again));
    assert_eq!(
        first.content(first.all_content()[0].0).frontmatter.title,
        "Public A"
    );
    let overlay = Arc::make_mut(pre.post_inputs.as_mut().unwrap());
    let old = &overlay.posts[0];
    overlay.posts[0] = PublishedPostInput::new(
        old.post_id.clone(),
        "2".into(),
        old.location.clone(),
        SourceEnvelope::parse(A.replace("Public A", "Published C")).unwrap(),
    )
    .unwrap();
    let next = ContentGraph::load_cached(tmp.path(), config, false, Some(&pre)).unwrap();
    assert!(!Arc::ptr_eq(&first, &next));
    assert_eq!(
        next.content(next.all_content()[0].0).frontmatter.title,
        "Published C"
    );
}

fn replace_source(pre: &mut PreloadedConfig, raw: &str) {
    let overlay = Arc::make_mut(pre.post_inputs.as_mut().unwrap());
    let old = &overlay.posts[0];
    overlay.posts[0] = PublishedPostInput::new(
        old.post_id.clone(),
        old.revision.clone(),
        old.location.clone(),
        SourceEnvelope::parse(raw.into()).unwrap(),
    )
    .unwrap();
}

#[test]
fn managed_graph_preserves_exact_body_and_legacy_relationships() {
    let (tmp, config, mut pre) = fixture();
    write_file(tmp.path(), B);
    let raw = "---\r\ntitle = \"Public A\"\r\ndate = \"2026-10-27\"\r\nrefs = [\"news/general/other\"]\r\nseries = \"ongoing\"\r\nepisode = 3\r\n---\r\n\r\n  Exact body\r\n";
    replace_source(&mut pre, raw);
    std::fs::write(
        tmp.path().join("content/news/general/other.typ"),
        A.replace("Public A", "Legacy other"),
    )
    .unwrap();
    let graph = ContentGraph::load(&tmp.path().join("content"), config, false, Some(&pre)).unwrap();
    assert_eq!(graph.all_content().len(), 2);
    let frozen = graph.resolve_wikilink("frozen").unwrap();
    let other = graph.resolve_wikilink("other").unwrap();
    assert_eq!(graph.content(frozen).typst_body, "\r\n  Exact body\r\n");
    assert_eq!(graph.captured_input(frozen).unwrap().envelope.raw(), raw);
    assert!(graph.captured_input(other).is_none());
    assert_eq!(graph.backlinks_to(other)[0].0, frozen);
    let (_, series, episode) = graph.series_of(frozen).unwrap();
    assert_eq!(series.slug, "ongoing");
    assert_eq!(episode, 3);
}

#[test]
fn managed_graph_filters_frozen_visibility_drafts_and_schedules() {
    let (tmp, config, mut pre) = fixture();
    for field in [
        "draft = true",
        "visibility = \"private\"",
        "publish_at = \"2999-01-01T00:00:00Z\"",
        "publish_at = \"2000-01-01\"",
        "publish_at = \"soon\"",
    ] {
        replace_source(
            &mut pre,
            &A.replace("---\nCaptured", &format!("{field}\n---\nCaptured")),
        );
        let graph = ContentGraph::load(
            &tmp.path().join("content"),
            config.clone(),
            false,
            Some(&pre),
        )
        .unwrap();
        assert!(graph.all_content().is_empty(), "{field}");
        let graph = ContentGraph::load(
            &tmp.path().join("content"),
            config.clone(),
            true,
            Some(&pre),
        )
        .unwrap();
        let id = graph.all_content()[0].0;
        assert!(graph.captured_input(id).is_some());
    }
}

#[test]
fn managed_graph_rejects_corrupt_overlay_before_reading_exports() {
    let (tmp, config, mut pre) = fixture();
    write_file(tmp.path(), "malformed private export");
    Arc::make_mut(pre.post_inputs.as_mut().unwrap()).posts[0].envelope_hash = "00".repeat(32);
    let error =
        ContentGraph::load(&tmp.path().join("content"), config, false, Some(&pre)).unwrap_err();
    assert!(error.to_string().contains("Published source hash mismatch"));
}

#[cfg(windows)]
#[test]
fn managed_graph_rejects_space_and_category_case_aliases() {
    for (from, to) in [("news", "NEWS"), ("news/general", "news/GENERAL")] {
        let (tmp, config, pre) = fixture();
        write_file(tmp.path(), B);
        std::fs::rename(
            tmp.path().join("content").join(from),
            tmp.path().join("content").join(to),
        )
        .unwrap();
        let error =
            ContentGraph::load(&tmp.path().join("content"), config, false, Some(&pre)).unwrap_err();
        assert!(
            error.to_string().contains("Managed namespace aliases"),
            "{error:#}"
        );
    }
}

#[test]
fn managed_graph_accepts_valid_envelope_with_mixed_delimiter_endings() {
    let (tmp, config, mut pre) = fixture();
    let raw = "---\rtitle='Mixed'\ndate='2026-10-27'\nrefs=['unknown']\n---\r\n\rBody\n";
    let captured = PublishedPostInput::new(
        "11111111-1111-4111-8111-111111111111".into(),
        "1".into(),
        location(),
        SourceEnvelope::parse(raw.into()).unwrap(),
    )
    .unwrap();
    Arc::make_mut(pre.post_inputs.as_mut().unwrap()).posts = vec![captured];
    let graph = ContentGraph::load(&tmp.path().join("content"), config, false, Some(&pre)).unwrap();
    let post = graph.content(graph.all_content()[0].0);
    assert_eq!(post.frontmatter.title, "Mixed");
    assert_eq!(post.frontmatter.refs, vec!["unknown"]);
    assert_eq!(post.typst_body, "\rBody\n");
    assert_eq!(
        graph
            .captured_input(graph.all_content()[0].0)
            .unwrap()
            .envelope
            .raw(),
        raw
    );
}
#[test]
fn managed_graph_tolerates_a_suppressed_name_the_filesystem_rejects() {
    let (tmp, config, mut pre) = fixture();
    // With no parent folder, Linux reports NotFound before it looks at the name.
    std::fs::create_dir_all(tmp.path().join("content/news/general")).unwrap();
    // Linux refuses the long name and Windows refuses the question mark.
    for slug in ["s".repeat(255), "a?b".to_string()] {
        Arc::make_mut(pre.post_inputs.as_mut().unwrap())
            .suppressed
            .insert(PostLocation { slug, ..location() });
    }
    let graph = ContentGraph::load(&tmp.path().join("content"), config, false, Some(&pre)).unwrap();
    assert_eq!(graph.all_content().len(), 1);
}
#[test]
fn managed_graph_tolerates_a_suppressed_category_equal_to_a_file() {
    let (tmp, config, mut pre) = fixture();
    let space = tmp.path().join("content/news");
    std::fs::create_dir_all(&space).unwrap();
    std::fs::write(space.join("notes"), "A file, not a category").unwrap();
    Arc::make_mut(pre.post_inputs.as_mut().unwrap())
        .suppressed
        .insert(PostLocation {
            category: "notes".into(),
            ..location()
        });
    let graph = ContentGraph::load(&tmp.path().join("content"), config, false, Some(&pre)).unwrap();
    assert_eq!(graph.all_content().len(), 1);
}
#[test]
fn managed_graph_tolerates_a_captured_post_whose_category_is_a_file() {
    let (tmp, config, mut pre) = fixture();
    let space = tmp.path().join("content/news");
    std::fs::create_dir_all(&space).unwrap();
    std::fs::write(space.join("notes"), "A file, not a category").unwrap();
    let blocked = PublishedPostInput::new(
        "22222222-2222-4222-8222-222222222222".into(),
        "1".into(),
        PostLocation {
            category: "notes".into(),
            ..location()
        },
        SourceEnvelope::parse(B.into()).unwrap(),
    )
    .unwrap();
    let overlay = Arc::make_mut(pre.post_inputs.as_mut().unwrap());
    overlay.suppressed.insert(blocked.location.clone());
    overlay.posts.push(blocked);
    let graph = ContentGraph::load(&tmp.path().join("content"), config, false, Some(&pre)).unwrap();
    assert!(
        graph
            .all_content()
            .iter()
            .any(|(id, _, _)| graph.content(*id).frontmatter.title == "Public A")
    );
}
