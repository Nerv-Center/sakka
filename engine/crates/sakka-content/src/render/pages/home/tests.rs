use super::*;
use crate::content::graph::build_test_graph;

/// The new-post button only works on the published site. In a preview it ran
/// in the sandbox and called the API from origin `null`.
#[test]
fn new_post_button_is_left_out_of_home_previews() {
    let themes = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
    let engine = TemplateEngine::load(&themes, &["vanilla-base"]).unwrap();
    let graph = build_test_graph();
    let sections = r#"[{"type":"spaces"}]"#;

    let published = render_home(&engine, &graph, &themes, sections).unwrap();
    assert!(published.contains("sakka-fab.js"), "published homepage");

    let chrome = PreviewChrome::default();
    let editor = render_home_preview(&engine, &graph, &themes, sections, &chrome, "light").unwrap();
    assert!(!editor.contains("sakka-fab.js"), "portal editor preview");
}
