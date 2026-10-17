/// Inject reader.js and meta tags into rendered page HTML.
///
/// reader.js is the unified site controls script — it creates the floating
/// button or top bar, handles reader settings, and injects admin controls
/// when the visitor is authenticated (via /api/auth/me).
///
/// Meta tags tell reader.js what edit/admin links to show for the current page:
/// - `sakka-edit`   — path to edit the current post in the CMS editor
/// - `sakka-admin`  — path to the space/settings admin page for the current space
/// - `sakka-new`    — kanri-relative path for a "New…" primary action (e.g. notes index)
pub fn inject_page_scripts(
    html: &str,
    base_url: &str,
    edit_path: Option<&str>,
    admin_path: Option<&str>,
) -> String {
    inject_page_scripts_ext(html, base_url, edit_path, admin_path, None)
}

/// Extended version with an optional `new_path` that adds a `sakka-new` meta tag.
/// reader.js renders this as a secondary "Add…" action in the admin section.
pub fn inject_page_scripts_ext(
    html: &str,
    base_url: &str,
    edit_path: Option<&str>,
    admin_path: Option<&str>,
    new_path: Option<&str>,
) -> String {
    // Build <head> injection: meta tags for reader.js admin section
    let mut head_inject = String::new();
    if let Some(ep) = edit_path {
        head_inject.push_str(&format!(
            r#"    <meta name="sakka-edit" content="{}">
"#,
            ep,
        ));
    }
    if let Some(ap) = admin_path {
        head_inject.push_str(&format!(
            r#"    <meta name="sakka-admin" content="{}">
"#,
            ap,
        ));
    }
    if let Some(np) = new_path {
        head_inject.push_str(&format!(
            r#"    <meta name="sakka-new" content="{}">
"#,
            np,
        ));
    }

    // Inject page-controls.css in <head> (theme-independent bar styles)
    head_inject.push_str(&format!(
        r#"    <link rel="stylesheet" href="{}/static/page-controls.css">
"#,
        base_url,
    ));

    // Build </body> injection: just reader.js (handles everything)
    let body_inject = format!(
        r#"    <script src="{}/static/reader.js" defer></script>
"#,
        base_url,
    );

    // Inject before </head> and </body>
    let result = html.replacen("</head>", &format!("{}</head>", head_inject), 1);
    result.replacen("</body>", &format!("{}</body>", body_inject), 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn injects_reader_script_and_css() {
        let html = "<html><head><title>Test</title></head><body><p>hi</p></body></html>";
        let result = inject_page_scripts(html, "https://example.com", None, None);

        assert!(result.contains("reader.js"));
        assert!(result.contains("page-controls.css"));
        assert!(!result.contains("admin-bar.js"));
    }

    #[test]
    fn includes_edit_meta_when_present() {
        let html = "<html><head></head><body></body></html>";
        let result = inject_page_scripts(html, "", Some("/edit/post"), None);

        assert!(result.contains(r#"name="sakka-edit" content="/edit/post""#));
    }

    #[test]
    fn omits_edit_meta_when_none() {
        let html = "<html><head></head><body></body></html>";
        let result = inject_page_scripts(html, "", None, None);

        assert!(!result.contains("sakka-edit"));
    }

    #[test]
    fn includes_admin_meta_when_present() {
        let html = "<html><head></head><body></body></html>";
        let result = inject_page_scripts(html, "", None, Some("spaces/blog"));

        assert!(result.contains(r#"name="sakka-admin" content="spaces/blog""#));
    }

    #[test]
    fn handles_missing_head_body_tags() {
        let html = "<p>No head or body tags</p>";
        let result = inject_page_scripts(html, "", None, None);

        assert!(result.contains("<p>No head or body tags</p>"));
    }

    #[test]
    fn includes_new_meta_when_present() {
        let html = "<html><head></head><body></body></html>";
        let result = inject_page_scripts_ext(html, "", None, None, Some("write/journal"));

        assert!(result.contains(r#"name="sakka-new" content="write/journal""#));
    }

    #[test]
    fn omits_new_meta_when_none() {
        let html = "<html><head></head><body></body></html>";
        let result = inject_page_scripts_ext(html, "", None, None, None);

        assert!(!result.contains("sakka-new"));
    }

    #[test]
    fn inject_page_scripts_delegates_to_ext_with_no_new() {
        let html = "<html><head></head><body></body></html>";
        let a = inject_page_scripts(
            html,
            "https://example.com",
            Some("edit/post"),
            Some("spaces/s"),
        );
        let b = inject_page_scripts_ext(
            html,
            "https://example.com",
            Some("edit/post"),
            Some("spaces/s"),
            None,
        );
        assert_eq!(a, b);
    }
}
