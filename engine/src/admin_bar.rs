/// Inject admin bar meta tags (before `</head>`) and script (before `</body>`)
/// into rendered page HTML. The admin-bar.js script enhances the standalone
/// reader button with admin controls (Edit, Dashboard, Rebuild) when the
/// visitor is authenticated. No static HTML blob is injected — the JS builds
/// admin controls dynamically at runtime.
pub fn inject_admin_bar(
    html: &str,
    base_url: &str,
    _admin_bar_style: &str,
    edit_path: Option<&str>,
    admin_path: Option<&str>,
) -> String {
    // Build <head> injection: meta tags for the JS to read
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

    // Build </body> injection: just the JS (no HTML — it injects into the reader popover)
    let body_inject = format!(
        r#"    <script src="{}/static/admin-bar.js" defer></script>
"#,
        base_url,
    );

    // Inject before </head> and </body>
    let result = if !head_inject.is_empty() {
        html.replacen("</head>", &format!("{}</head>", head_inject), 1)
    } else {
        html.to_string()
    };
    result.replacen("</body>", &format!("{}</body>", body_inject), 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn injects_script_tag() {
        let html = "<html><head><title>Test</title></head><body><p>hi</p></body></html>";
        let result = inject_admin_bar(html, "https://example.com", "floating", None, None);

        assert!(result.contains("admin-bar.js"));
        // No longer injects static HTML blobs or CSS preload
        assert!(!result.contains("sakka-bar-floating"));
    }

    #[test]
    fn includes_edit_meta_when_present() {
        let html = "<html><head></head><body></body></html>";
        let result = inject_admin_bar(html, "", "floating", Some("/edit/post"), None);

        assert!(result.contains(r#"name="sakka-edit" content="/edit/post""#));
    }

    #[test]
    fn omits_edit_meta_when_none() {
        let html = "<html><head></head><body></body></html>";
        let result = inject_admin_bar(html, "", "floating", None, None);

        assert!(!result.contains("sakka-edit"));
    }

    #[test]
    fn includes_admin_meta_when_present() {
        let html = "<html><head></head><body></body></html>";
        let result = inject_admin_bar(html, "", "floating", None, Some("spaces/blog"));

        assert!(result.contains(r#"name="sakka-admin" content="spaces/blog""#));
    }

    #[test]
    fn handles_missing_head_body_tags() {
        let html = "<p>No head or body tags</p>";
        let result = inject_admin_bar(html, "", "floating", None, None);

        assert!(result.contains("<p>No head or body tags</p>"));
    }
}
