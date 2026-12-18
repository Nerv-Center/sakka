//! Builder assets regression tests.

use super::*;

#[test]
fn reader_cache_versions_follow_final_theme_assets() {
    use sha2::{Digest, Sha256};
    let tmp = TempDir::new().unwrap();
    let project = tmp.path().join("site");
    fs::create_dir_all(&project).unwrap();
    fs::write(
        project.join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"https://example.com\"\n",
    )
    .unwrap();
    let output = project.join("public");
    let source = format!(
        "<html><head></head><body>{}</body></html>",
        "content ".repeat(200)
    );
    let mut urls = Vec::new();
    for script in [
        "console.log('first theme');",
        "console.log('overridden theme');",
    ] {
        let generation = crate::publication::BuildGeneration::begin(&output).unwrap();
        fs::create_dir_all(generation.path().join("static")).unwrap();
        fs::write(generation.path().join("static/reader.js"), script).unwrap();
        fs::write(
            generation.path().join("static/page-controls.css"),
            "body{color:black}",
        )
        .unwrap();
        fs::write(
            generation.path().join("index.html"),
            crate::page_controls::inject_page_scripts(&source, "https://example.com", None, None),
        )
        .unwrap();
        let digest: String = Sha256::digest(script.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let expected = format!("reader.js?v={digest}");
        // Exercise real finalization with manually staged final theme assets.
        crate::builder::pipeline::finish(&project, generation, true).unwrap();
        let published = crate::publication::Snapshot::open(&output).unwrap();
        let html = fs::read_to_string(published.path().join("index.html")).unwrap();
        assert!(
            html.contains(&expected),
            "URL did not track served bytes: {html}"
        );
        assert!(html.contains("page-controls.css?v="));
        let mut compressed_html = String::new();
        let gzip = fs::read(published.path().join("index.html.gz")).unwrap();
        std::io::Read::read_to_string(
            &mut flate2::read::GzDecoder::new(&gzip[..]),
            &mut compressed_html,
        )
        .unwrap();
        assert_eq!(compressed_html, html);
        urls.push(expected);
    }
    assert_ne!(urls[0], urls[1]);
}

/// Regression: `ServeDir` is configured with `.precompressed_br()` /
/// `.precompressed_gzip()`, so a page rewritten *after* its `.br`/`.gz` were
/// generated must have those variants refreshed. Otherwise every
/// compression-capable browser (i.e. all of them) is served the
/// pre-injection HTML and the injected background/decoration script silently
/// never loads — the bug that made per-scope backgrounds fail to render.
#[tokio::test]
async fn inject_refreshes_stale_precompressed_variants() {
    use std::io::Read;

    let tmp = TempDir::new().unwrap();
    let page = tmp.path().join("index.html");
    // Large enough to clear the 1 KB precompression threshold.
    let pre = format!("<html><body>{}</body></html>", "padding ".repeat(300));
    fs::write(&page, &pre).unwrap();

    // Simulate a prior `precompress_static_assets` pass: variants compress
    // the PRE-injection HTML (no script tag).
    write_precompressed_variants(&page, pre.as_bytes()).unwrap();
    assert!(page.with_extension("html.gz").exists());
    assert!(page.with_extension("html.br").exists());

    // Inject the background config script (as `inject_bg_effect` does).
    inject_script_into_all_html(
        tmp.path(),
        r#"<script src="/static/bg-config.js"></script>"#,
        "bg-config.js",
    )
    .await
    .unwrap();

    // Plain HTML now references the script.
    assert!(
        fs::read_to_string(&page).unwrap().contains("bg-config.js"),
        "plain HTML was not injected",
    );

    // The gzip variant must decompress to the INJECTED HTML, not stale bytes.
    let gz = fs::read(page.with_extension("html.gz")).unwrap();
    let mut gz_out = String::new();
    flate2::read::GzDecoder::new(&gz[..])
        .read_to_string(&mut gz_out)
        .unwrap();
    assert!(
        gz_out.contains("bg-config.js"),
        "stale .gz variant would serve pre-injection HTML",
    );

    // Same for the Brotli variant.
    let br = fs::read(page.with_extension("html.br")).unwrap();
    let mut br_out = String::new();
    brotli::Decompressor::new(&br[..], 4096)
        .read_to_string(&mut br_out)
        .unwrap();
    assert!(
        br_out.contains("bg-config.js"),
        "stale .br variant would serve pre-injection HTML",
    );
}

/// The refresh mirrors what precompression chose: a page with no
/// precompressed variants must not gain them on injection, so ServeDir keeps
/// falling back to the plain (uncompressed) file.
#[tokio::test]
async fn inject_does_not_create_variants_when_none_exist() {
    let tmp = TempDir::new().unwrap();
    let page = tmp.path().join("index.html");
    fs::write(&page, "<html><body>x</body></html>").unwrap();

    inject_script_into_all_html(
        tmp.path(),
        r#"<script src="/static/bg-config.js"></script>"#,
        "bg-config.js",
    )
    .await
    .unwrap();

    assert!(fs::read_to_string(&page).unwrap().contains("bg-config.js"));
    assert!(
        !page.with_extension("html.gz").exists(),
        "must not create .gz"
    );
    assert!(
        !page.with_extension("html.br").exists(),
        "must not create .br"
    );
}

/// Component + custom CSS is appended to `style.css` *after* the
/// precompression pass, so its variants must be refreshed too — otherwise a
/// custom-CSS change is served stale to compressed clients (same root cause
/// as the HTML staleness, for the shared stylesheet).
#[tokio::test]
async fn refresh_appended_static_variants_updates_style_css() {
    use std::io::Read;

    let tmp = TempDir::new().unwrap();
    let static_dir = tmp.path().join("static");
    fs::create_dir_all(&static_dir).unwrap();
    let style = static_dir.join("style.css");

    // Precompressed at "build time", before custom CSS is appended.
    let before = format!("body{{color:#000}}{}", "/* pad */".repeat(200));
    fs::write(&style, &before).unwrap();
    write_precompressed_variants(&style, before.as_bytes()).unwrap();

    // Custom CSS appended after precompression.
    let after = format!("{before}\n/* custom */\n.x{{color:red}}");
    fs::write(&style, &after).unwrap();

    refresh_appended_static_variants(tmp.path()).await.unwrap();

    let gz = fs::read(style.with_extension("css.gz")).unwrap();
    let mut out = String::new();
    flate2::read::GzDecoder::new(&gz[..])
        .read_to_string(&mut out)
        .unwrap();
    assert!(
        out.contains("/* custom */"),
        "style.css.gz was not refreshed after append"
    );
}

/// The injection walks nested and linked page directories and leaves
/// `static/` and hidden directories alone.
#[cfg(unix)]
#[tokio::test]
async fn inject_walks_page_directories_but_not_static_or_hidden_ones() {
    let tmp = TempDir::new().unwrap();
    let page = "<html><body>x</body></html>";
    let linked = TempDir::new().unwrap();
    fs::write(linked.path().join("index.html"), page).unwrap();
    std::os::unix::fs::symlink(linked.path(), tmp.path().join("linked")).unwrap();
    for dir in ["blogs/news/entry", "static", ".hidden"] {
        fs::create_dir_all(tmp.path().join(dir)).unwrap();
        fs::write(tmp.path().join(dir).join("index.html"), page).unwrap();
    }

    inject_script_into_all_html(
        tmp.path(),
        r#"<script src="/static/bg-config.js"></script>"#,
        "bg-config.js",
    )
    .await
    .unwrap();

    let injected = |path: &Path| fs::read_to_string(path).unwrap().contains("bg-config.js");
    assert!(injected(&tmp.path().join("blogs/news/entry/index.html")));
    assert!(injected(&linked.path().join("index.html")));
    assert!(!injected(&tmp.path().join("static/index.html")));
    assert!(!injected(&tmp.path().join(".hidden/index.html")));
}

/// Built theme stylesheets take the same refresh as the site stylesheet.
#[tokio::test]
async fn refresh_appended_static_variants_updates_theme_styles() {
    use std::io::Read;

    let tmp = TempDir::new().unwrap();
    let style = tmp.path().join("static/themes/editorial/style.css");
    fs::create_dir_all(style.parent().unwrap()).unwrap();
    fs::create_dir_all(tmp.path().join("static/themes/bare")).unwrap();
    let before = format!("body{{color:#000}}{}", "/* pad */".repeat(200));
    fs::write(&style, &before).unwrap();
    write_precompressed_variants(&style, before.as_bytes()).unwrap();
    fs::write(&style, format!("{before}\n/* custom */\n")).unwrap();

    refresh_appended_static_variants(tmp.path()).await.unwrap();

    let gz = fs::read(style.with_extension("css.gz")).unwrap();
    let mut out = String::new();
    flate2::read::GzDecoder::new(&gz[..])
        .read_to_string(&mut out)
        .unwrap();
    assert!(out.ends_with("/* custom */\n"), "{out}");
    assert!(!tmp.path().join("static/themes/bare/style.css").exists());
}

/// Custom CSS reaches the site stylesheet and every built theme stylesheet,
/// and creates none where a theme built no stylesheet.
#[tokio::test]
async fn custom_css_reaches_every_built_style() {
    let tmp = TempDir::new().unwrap();
    let styles = [
        tmp.path().join("static/style.css"),
        tmp.path().join("static/themes/editorial/style.css"),
        tmp.path().join("static/themes/terminal/style.css"),
    ];
    for style in &styles {
        fs::create_dir_all(style.parent().unwrap()).unwrap();
        fs::write(style, "body {}\n").unwrap();
    }
    fs::create_dir_all(tmp.path().join("static/themes/bare")).unwrap();

    crate::builder::enrichment::append_custom_css(tmp.path(), ".x { color: red }")
        .await
        .unwrap();

    for style in &styles {
        assert_eq!(
            fs::read_to_string(style).unwrap(),
            "body {}\n\n/* custom css */\n.x { color: red }\n"
        );
    }
    assert!(!tmp.path().join("static/themes/bare/style.css").exists());
}

// ── copy_dir_recursive: symlink skipping ──────────────────────────

#[cfg(unix)]
#[test]
fn copy_dir_recursive_skips_symlinks() {
    let src = TempDir::new().unwrap();
    let dst = TempDir::new().unwrap();

    // Create a regular file and a symlink
    fs::write(src.path().join("real.txt"), "hello").unwrap();
    std::os::unix::fs::symlink("/etc/passwd", src.path().join("evil_link")).unwrap();

    copy_dir_recursive(src.path(), &dst.path().join("out")).unwrap();

    assert!(dst.path().join("out/real.txt").exists());
    assert!(
        !dst.path().join("out/evil_link").exists(),
        "symlink must be skipped"
    );
}

#[test]
fn copy_dir_recursive_copies_nested_dirs() {
    let src = TempDir::new().unwrap();
    let dst = TempDir::new().unwrap();

    let sub = src.path().join("a").join("b");
    fs::create_dir_all(&sub).unwrap();
    fs::write(sub.join("deep.txt"), "nested").unwrap();

    copy_dir_recursive(src.path(), &dst.path().join("out")).unwrap();

    assert_eq!(
        fs::read_to_string(dst.path().join("out/a/b/deep.txt")).unwrap(),
        "nested"
    );
}

// ── CSS minifier ─────────────────────────────────────────────────
// Behavioural minify contracts (comments, strings, the early-terminated-
// comment warning) live with the implementation in sakka-css. Here: the
// pipeline seam and the shipped-scaffold guard.

#[test]
fn scaffold_theme_css_parses_clean() {
    // Every shipped theme stylesheet must minify with ZERO parse
    // recoveries: a warning means a browser silently drops rules — the
    // .space-card[data-archetype] container-query rule shipped exactly
    // that way (a comment whose text contained `*/`).
    let scaffold = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("scaffold")
        .join("themes");
    let mut checked = 0;
    for entry in walkdir::WalkDir::new(&scaffold)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if path.extension().and_then(|e| e.to_str()) != Some("css") || name.ends_with(".min.css") {
            continue;
        }
        let source = fs::read_to_string(path).unwrap();
        let result = sakka_css::minify(&source);
        assert!(
            result.warnings.is_empty(),
            "{} has CSS a browser would silently drop:\n  {}",
            path.display(),
            result.warnings.join("\n  "),
        );
        checked += 1;
    }
    assert!(
        checked >= 3,
        "expected scaffold theme css files, found {checked}"
    );
}

// ── Theme stylesheet bundling ────────────────────────────────────

fn scaffold_themes() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("scaffold")
        .join("themes")
}

#[test]
fn built_vanilla_style_css_has_no_local_imports() {
    let tmp = TempDir::new().unwrap();
    let out = tmp.path().join("out");
    copy_theme_static_assets(
        &scaffold_themes(),
        &out,
        "vanilla-base",
        &["vanilla-base", "terminal"],
    )
    .unwrap();
    for style in [
        out.join("static/style.css"),
        out.join("static/themes/vanilla-base/style.css"),
        // A child without its own static/ publishes vanilla's stylesheet.
        out.join("static/themes/terminal/style.css"),
    ] {
        let css = fs::read_to_string(&style).unwrap();
        assert!(
            !css.contains("@import"),
            "{} keeps an @import",
            style.display()
        );
        assert!(
            css.contains(".figure-lightbox"),
            "{} lacks the lightbox rules",
            style.display()
        );
        assert!(
            css.find(".figure-lightbox").unwrap() < css.find("/* identity */").unwrap(),
            "{}: tokens and identity CSS still come after the theme's rules",
            style.display()
        );
        let minified = sakka_css::minify(&css);
        assert!(minified.warnings.is_empty(), "{:?}", minified.warnings);
    }
}

/// A missing local import must not stop a site from publishing: the file is
/// published with its imports as written, and the browser requests the import
/// as it always did. Its rules outside a layer still go into the theme layer.
#[test]
fn theme_with_a_missing_import_publishes_its_stylesheet_unbundled() {
    let tmp = TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    let out = tmp.path().join("out");
    let source = "@layer theme;
@import url(\"gone.css\") layer(theme);
.kept { color: red; }
";
    write_theme_with_static(&themes, "broken-import", source);
    copy_theme_static_assets(&themes, &out, "broken-import", &["broken-import"]).unwrap();
    let css = fs::read_to_string(out.join("static/style.css")).unwrap();
    assert_eq!(
        css,
        "@layer theme, sakka-tokens, sakka-settings, sakka-reader;
@layer theme;
@import url(\"gone.css\") layer(theme);
@layer theme {
.kept { color: red; }
}
"
    );
}

/// The copy skips a symlinked `style.css`; bundling must neither publish what
/// it points at nor fail the build over it.
#[test]
fn symlinked_style_css_is_not_published() {
    let tmp = TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    let out = tmp.path().join("out");
    let secret = tmp.path().join("secret.css");
    fs::write(&secret, ".secret { color: red; }").unwrap();
    write_theme_with_static(&themes, "base", ".base-rule {}");
    let child = themes.join("child");
    fs::create_dir_all(child.join("static")).unwrap();
    fs::write(
        child.join("theme.toml"),
        "inherits = \"base\"
",
    )
    .unwrap();
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&secret, child.join("static/style.css"));
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_file(&secret, child.join("static/style.css"));
    if linked.is_err() {
        eprintln!("skipped: this system does not allow creating symlinks");
        return;
    }
    copy_theme_static_assets(&themes, &out, "child", &["child"]).unwrap();
    let css = fs::read_to_string(out.join("static/themes/child/style.css")).unwrap();
    // The base's stylesheet, put in the theme layer since it uses none.
    assert_eq!(
        css,
        "@layer theme, sakka-tokens, sakka-settings, sakka-reader;\n@layer theme {\n.base-rule {}\n}"
    );
}

/// Generated font faces replace the hand-written ones in the theme's own
/// `style.css`; a face declared in a file it imports is the author's and stays.
#[test]
fn font_faces_from_imported_files_survive_font_generation() {
    let tmp = TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    let out = tmp.path().join("out");
    write_theme_with_static(
        &themes,
        "fonts",
        "@layer theme;
@import url(\"fonts.css\") layer(theme);
         @font-face { font-family: \"Old\"; src: url(\"fonts/old.woff2\"); }
.a { color: red; }
",
    );
    let static_dir = themes.join("fonts/static");
    fs::write(
        static_dir.join("fonts.css"),
        "@font-face { font-family: \"Custom\"; src: url(\"custom.woff2\"); }
",
    )
    .unwrap();
    fs::create_dir_all(static_dir.join("fonts")).unwrap();
    fs::write(static_dir.join("fonts/example.woff2"), b"fixture").unwrap();

    copy_theme_static_assets(&themes, &out, "fonts", &["fonts"]).unwrap();
    let css = fs::read_to_string(out.join("static/style.css")).unwrap();
    assert!(css.contains("font-family: \"Custom\""), "{css}");
    assert!(!css.contains("\"Old\""), "{css}");
    assert!(css.contains("fonts/example.woff2"), "{css}");
    assert!(!css.contains("@import"), "{css}");
}

/// A user child theme that ships a complete `static/style.css` of its own,
/// written before vanilla split its stylesheet into imported files, still
/// builds. Its file replaces vanilla's, as any child file does.
#[test]
fn child_theme_with_own_style_css_builds() {
    let tmp = TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    let out = tmp.path().join("out");
    copy_dir_recursive(
        &scaffold_themes().join("vanilla-base"),
        &themes.join("vanilla-base"),
    )
    .unwrap();
    let child = themes.join("mine");
    fs::create_dir_all(child.join("static")).unwrap();
    fs::write(child.join("theme.toml"), "inherits = \"vanilla-base\"\n").unwrap();
    fs::write(
        child.join("static/style.css"),
        "@layer theme;\n@layer theme {\n.mine-rule { color: rgb(1, 2, 3); }\n}\n",
    )
    .unwrap();

    copy_theme_static_assets(&themes, &out, "mine", &["mine", "vanilla-base"]).unwrap();

    for style in [
        out.join("static/style.css"),
        out.join("static/themes/mine/style.css"),
    ] {
        let css = fs::read_to_string(&style).unwrap();
        assert!(css.contains(".mine-rule"), "{}:\n{css}", style.display());
        assert!(!css.contains("@import"), "{}", style.display());
        assert!(
            !css.contains(".figure-lightbox"),
            "{}: the child's file replaces vanilla's",
            style.display()
        );
        // The font faces generated from vanilla's fonts follow the child's rules.
        assert!(
            css.find(".mine-rule").unwrap() < css.find("@font-face").unwrap(),
            "{}",
            style.display()
        );
        assert!(sakka_css::minify(&css).warnings.is_empty());
    }
    let vanilla = fs::read_to_string(out.join("static/themes/vanilla-base/style.css")).unwrap();
    assert!(vanilla.contains(".figure-lightbox") && !vanilla.contains("@import"));
}

// ── JS comment stripper ──────────────────────────────────────────

#[test]
fn strip_js_comments_single_line() {
    let input = "var x = 1; // comment\nvar y = 2;";
    let out = strip_js_comments(input);
    assert!(!out.contains("// comment"));
    assert!(out.contains("var x = 1;"));
    assert!(out.contains("var y = 2;"));
}

#[test]
fn strip_js_comments_multi_line() {
    let input = "/* block\n   comment */\nvar x = 1;";
    let out = strip_js_comments(input);
    assert!(!out.contains("block"));
    assert!(out.contains("var x = 1;"));
}

#[test]
fn strip_js_comments_preserves_strings() {
    let input = r#"var s = "hello // world"; var t = '/* test */';"#;
    let out = strip_js_comments(input);
    assert!(out.contains("hello // world"));
    assert!(out.contains("/* test */"));
}

#[test]
fn strip_js_comments_collapses_whitespace() {
    let input = "var  x  =  1;\n\n\nvar  y  =  2;";
    let out = strip_js_comments(input);
    assert!(!out.contains("  "));
    assert!(!out.contains("\n\n"));
}

#[test]
fn strip_js_comments_preserves_newlines_for_asi() {
    // Newlines matter for automatic semicolon insertion
    let input = "return\n42";
    let out = strip_js_comments(input);
    assert!(out.contains('\n'));
}

#[test]
fn minify_static_skips_min_files() {
    let tmp = TempDir::new().unwrap();
    let js = tmp.path().join("lib.min.js");
    let content = "var x  =  1; // should not change";
    fs::write(&js, content).unwrap();

    minify_js_file(&js).unwrap();

    assert_eq!(fs::read_to_string(&js).unwrap(), content);
}

#[test]
fn minify_classic_script_keeps_block_functions_from_shadowing_closures() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("video.js");
    fs::write(
        &path,
        r#"
        document.querySelectorAll('.page-video').forEach(function(container) {
            var trigger = container.querySelector('button');
            trigger.addEventListener('click', function() {
                var source = container.dataset.videoUrl;
                if (source) {
                    var dialog = document.createElement('dialog');
                    function dismiss() { dialog.close(); trigger.focus(); }
                    dialog.addEventListener('cancel', dismiss);
                    document.body.appendChild(dialog);
                    dialog.showModal();
                }
            });
        });
    "#,
    )
    .unwrap();
    minify_js_file(&path).unwrap();
    let output = fs::read_to_string(&path).unwrap();
    // In a non-strict classic script, the block function also creates a
    // function-scoped binding (Annex B). Reusing the closed-over container's
    // name makes the dataset read hit that hoisted, undefined binding.
    let access = regex::Regex::new(r"([A-Za-z_$][\w$]*)\.dataset\.videoUrl").unwrap();
    let container = &access.captures(&output).unwrap()[1];
    assert!(
        !output.contains(&format!("function {container}(")),
        "{output}"
    );
}

#[test]
fn minify_classic_script_preserves_globals_and_module_exports() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("widget.js");
    fs::write(
        &path,
        "var publicWidgetName = 'Widget'; function publicWidget() { return publicWidgetName; }",
    )
    .unwrap();
    minify_js_file(&path).unwrap();
    let output = fs::read_to_string(&path).unwrap();
    assert!(output.contains("publicWidgetName"), "{output}");
    assert!(output.contains("publicWidget("), "{output}");
    fs::write(&path, "export function publicWidget() { return 'Widget'; }").unwrap();
    minify_js_file(&path).unwrap();
    assert!(fs::read_to_string(&path).unwrap().contains("export"));
}

#[test]
fn minify_css_file_works_on_real_file() {
    let tmp = TempDir::new().unwrap();
    let css = tmp.path().join("test.css");
    fs::write(&css, "/* comment */\nbody { margin: 0; }\n").unwrap();

    minify_css_file(&css).unwrap();

    let result = fs::read_to_string(&css).unwrap();
    assert!(!result.contains("comment"));
    assert!(result.contains("body{margin:0"), "got: {result}");
}

#[test]
fn minify_css_file_leaves_a_file_past_the_size_limit_as_written() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("style.css");
    let rule = "a { color: red; }\n";
    let css = rule.repeat(MAX_MINIFIED_CSS_BYTES as usize / rule.len() + 1);
    fs::write(&path, &css).unwrap();

    minify_css_file(&path).unwrap();

    assert_eq!(fs::read_to_string(&path).unwrap(), css);
}

#[test]
fn minify_css_file_minifies_a_file_at_the_size_limit() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("style.css");
    let rule = "a { color: red; }\n";
    let css = rule.repeat(MAX_MINIFIED_CSS_BYTES as usize / rule.len());
    fs::write(&path, &css).unwrap();

    minify_css_file(&path).unwrap();

    let minified = fs::read_to_string(&path).unwrap();
    assert!(minified.len() < css.len(), "{} bytes", minified.len());
}

// ── Property-based tests ─────────────────────────────────────────

mod proptests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        // No `output_no_larger` property: a real printer may re-serialize a
        // degenerate tiny input longer; the pipeline invariant (never grow
        // a FILE) lives in minify_css_file's `result.css.len() < source.len()`
        // write gate.
        #[test]
        fn minify_css_never_panics(s in "\\PC*") {
            let _ = sakka_css::minify(&s);
        }

        #[test]
        fn minify_css_idempotent(s in "\\PC{0,200}") {
            // Idempotence only holds for input that parses CLEANLY. The
            // minifier RECOVERS from malformed CSS (error_recovery), and
            // recovery is not idempotent — garbage like ":x\{{" recovers to
            // "…{{}" then to "…{}" on the second pass. Production only ever
            // minifies real, valid theme CSS once (scaffold_theme_css_parses_
            // clean asserts zero warnings), so scope the property to the
            // clean domain rather than assert it over arbitrary bytes.
            let first = sakka_css::minify(&s);
            if first.warnings.is_empty() {
                prop_assert_eq!(sakka_css::minify(&first.css).css, first.css);
            }
        }

        #[test]
        fn minify_css_preserves_strings(content in "[a-zA-Z0-9 ]{1,30}") {
            let input = format!(r#"a {{ content: "{}"; }}"#, content);
            let out = sakka_css::minify(&input).css;
            prop_assert!(out.contains(&content), "string content lost: {}", out);
        }

        #[test]
        fn strip_js_comments_never_panics(s in "\\PC*") {
            let _ = strip_js_comments(&s);
        }

        #[test]
        fn strip_js_comments_output_no_larger(s in "\\PC{0,500}") {
            let out = strip_js_comments(&s);
            prop_assert!(out.len() <= s.len(), "output {} > input {}", out.len(), s.len());
        }

        #[test]
        fn strip_js_comments_preserves_strings(content in "[a-zA-Z0-9 ]{1,30}") {
            let input = format!(r#"var s = "{}"; var x = 1;"#, content);
            let out = strip_js_comments(&input);
            prop_assert!(out.contains(&content), "string content lost: {}", out);
        }
    }
}

#[test]
fn final_compression_refreshes_existing_variants_after_file_shrinks() {
    use std::io::Read;
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("index.html");
    let before = "old content ".repeat(150);
    fs::write(&path, &before).unwrap();
    write_precompressed_variants(&path, before.as_bytes()).unwrap();
    fs::write(&path, "final hook output").unwrap();
    crate::builder::assets::precompress_static_assets(tmp.path()).unwrap();
    let mut gzip =
        flate2::read::GzDecoder::new(fs::File::open(path.with_extension("html.gz")).unwrap());
    let mut decoded = String::new();
    gzip.read_to_string(&mut decoded).unwrap();
    assert_eq!(decoded, "final hook output");
    let mut brotli = brotli::Decompressor::new(
        fs::File::open(path.with_extension("html.br")).unwrap(),
        4096,
    );
    decoded.clear();
    brotli.read_to_string(&mut decoded).unwrap();
    assert_eq!(decoded, "final hook output");
}
