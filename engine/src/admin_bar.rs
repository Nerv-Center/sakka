/// Static HTML for both admin bar variants (floating + strip).
/// The JS (`admin-bar.js`) reads meta tags to decide which one to show.
const ADMIN_BAR_HTML: &str = r##"
<!-- Admin bar: floating variant -->
<div id="sakka-bar-floating" class="sakka-bar sakka-bar--floating" hidden>
    <div class="sakka-bar-panel">
        <div class="sakka-bar-section-label">Admin</div>
        <nav class="sakka-bar-nav">
            <a href="/_kanri/editor/" class="primary sakka-bar-edit-link">
                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M11 4H4a2 2 0 00-2 2v14a2 2 0 002 2h14a2 2 0 002-2v-7"/><path d="M18.5 2.5a2.121 2.121 0 013 3L12 15l-4 1 1-4 9.5-9.5z"/></svg>
                Edit this page
            </a>
            <a href="/_kanri/" class="sakka-bar-dashboard-link">
                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M3 9l9-7 9 7v11a2 2 0 01-2 2H5a2 2 0 01-2-2z"/><polyline points="9 22 9 12 15 12 15 22"/></svg>
                Dashboard
            </a>
        </nav>
        <div class="sakka-bar-divider"></div>
        <div class="sakka-bar-section-label">Reader</div>
        <div class="sakka-bar-reader-row">
            <span class="label">Font</span>
            <div class="sakka-bar-reader-toggle" data-setting="font">
                <button class="active" data-val="sans">Sans</button>
                <button data-val="serif">Serif</button>
            </div>
        </div>
        <div class="sakka-bar-reader-row">
            <span class="label">Size</span>
            <div class="sakka-bar-reader-toggle" data-setting="fontsize">
                <button data-val="small" style="font-size:0.7em">A</button>
                <button class="active" data-val="medium">A</button>
                <button data-val="large" style="font-size:1.1em">A</button>
            </div>
        </div>
        <div class="sakka-bar-reader-row">
            <span class="label">Width</span>
            <div class="sakka-bar-reader-toggle" data-setting="width">
                <button data-val="narrow">Narrow</button>
                <button class="active" data-val="normal">Normal</button>
                <button data-val="wide">Wide</button>
            </div>
        </div>
        <div class="sakka-bar-divider"></div>
        <div class="sakka-bar-section-label">Bar Style</div>
        <div class="sakka-bar-reader-row">
            <span class="label">Style</span>
            <div class="sakka-bar-reader-toggle sakka-bar-style-toggle" data-setting="bar-style">
                <button class="active" data-val="floating">Float</button>
                <button data-val="strip">Strip</button>
            </div>
        </div>
        <div class="sakka-bar-divider"></div>
        <div class="sakka-bar-footer">
            <span class="sakka-bar-user">admin</span>
            <button class="sakka-bar-rebuild" title="Rebuild site">
                <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"><polyline points="23 4 23 10 17 10"/><path d="M20.49 15a9 9 0 11-2.12-9.36L23 10"/></svg>
                Rebuild
            </button>
        </div>
    </div>
    <button class="sakka-bar-toggle" aria-label="Admin menu" aria-expanded="false" title="Admin">
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M3 9l9-7 9 7v11a2 2 0 01-2 2H5a2 2 0 01-2-2z"/><polyline points="9 22 9 12 15 12 15 22"/></svg>
    </button>
</div>
<!-- Admin bar: strip variant -->
<div id="sakka-bar-strip" class="sakka-bar sakka-bar--strip" hidden>
    <a href="/_kanri/" class="sakka-bar-brand">
        <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"><path d="M3 9l9-7 9 7v11a2 2 0 01-2 2H5a2 2 0 01-2-2z"/><polyline points="9 22 9 12 15 12 15 22"/></svg>
        Sakka
    </a>
    <a href="/_kanri/" class="sakka-bar-edit">
        <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"><path d="M11 4H4a2 2 0 00-2 2v14a2 2 0 002 2h14a2 2 0 002-2v-7"/><path d="M18.5 2.5a2.121 2.121 0 013 3L12 15l-4 1 1-4 9.5-9.5z"/></svg>
        <span class="sakka-bar-edit-text">Edit</span>
    </a>
    <button class="sakka-bar-rebuild" title="Rebuild site">
        <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"><polyline points="23 4 23 10 17 10"/><path d="M20.49 15a9 9 0 11-2.12-9.36L23 10"/></svg>
        Rebuild
    </button>
    <div class="sakka-bar-spacer"></div>
    <div class="sakka-bar-reader-dropdown">
        <button class="sakka-bar-reader-btn">
            <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 7V4h16v3"/><path d="M9 20h6"/><path d="M12 4v16"/></svg>
            Reader
        </button>
        <div class="sakka-bar-reader-panel">
            <div class="sakka-bar-reader-row">
                <span class="label">Font</span>
                <div class="sakka-bar-reader-toggle" data-setting="font">
                    <button class="active" data-val="sans">Sans</button>
                    <button data-val="serif">Serif</button>
                </div>
            </div>
            <div class="sakka-bar-reader-row">
                <span class="label">Size</span>
                <div class="sakka-bar-reader-toggle" data-setting="fontsize">
                    <button data-val="small" style="font-size:0.7em">A</button>
                    <button class="active" data-val="medium">A</button>
                    <button data-val="large" style="font-size:1.1em">A</button>
                </div>
            </div>
            <div class="sakka-bar-reader-row">
                <span class="label">Width</span>
                <div class="sakka-bar-reader-toggle" data-setting="width">
                    <button data-val="narrow">Narrow</button>
                    <button class="active" data-val="normal">Normal</button>
                    <button data-val="wide">Wide</button>
                </div>
            </div>
        </div>
    </div>
    <div class="sakka-bar-sep"></div>
    <span class="sakka-bar-user">admin</span>
</div>
"##;

/// Inject admin bar meta tags (before `</head>`) and HTML + script (before
/// `</body>`) into rendered page HTML.  This runs at the engine level so
/// every theme gets the admin bar automatically.
pub fn inject_admin_bar(
    html: &str,
    base_url: &str,
    admin_bar_style: &str,
    edit_path: Option<&str>,
    admin_path: Option<&str>,
) -> String {
    // Build <head> injection: meta tags + CSS
    let mut head_inject = format!(
        r#"    <meta name="sakka-bar-style" content="{}">
"#,
        admin_bar_style,
    );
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
    // Preload admin-bar CSS without render-blocking. The bar starts hidden,
    // so we hint the browser to fetch early but don't block first paint.
    // admin-bar.js applies the stylesheet once it runs.
    head_inject.push_str(&format!(
        r#"    <link rel="preload" href="{}/static/admin-bar.css" as="style">
"#,
        base_url,
    ));

    // Build </body> injection: bar HTML + JS
    let body_inject = format!(
        r#"{}    <script src="{}/static/admin-bar.js" defer></script>
"#,
        ADMIN_BAR_HTML,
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
    fn admin_bar_injects_meta_and_scripts() {
        let html = "<html><head><title>Test</title></head><body><p>hi</p></body></html>";
        let result = inject_admin_bar(html, "https://example.com", "floating", None, None);

        assert!(result.contains(r#"name="sakka-bar-style" content="floating""#));
        assert!(result.contains("admin-bar.css"));
        assert!(result.contains("admin-bar.js"));
    }

    #[test]
    fn admin_bar_includes_edit_path_when_present() {
        let html = "<html><head></head><body></body></html>";
        let result = inject_admin_bar(html, "", "floating", Some("/edit/post"), None);

        assert!(result.contains(r#"name="sakka-edit" content="/edit/post""#));
    }

    #[test]
    fn admin_bar_omits_edit_path_when_none() {
        let html = "<html><head></head><body></body></html>";
        let result = inject_admin_bar(html, "", "floating", None, None);

        assert!(!result.contains("sakka-edit"));
    }

    #[test]
    fn admin_bar_handles_missing_head_body_tags() {
        let html = "<p>No head or body tags</p>";
        let result = inject_admin_bar(html, "", "floating", None, None);

        assert!(result.contains("<p>No head or body tags</p>"));
    }
}
