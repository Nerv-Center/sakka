    use super::*;

    // --- preprocess_wikilinks tests ---

    #[test]
    fn test_preprocess_wikilinks_basic() {
        let src = "See [[goku]] for details.";
        let out = preprocess_wikilinks(src);
        assert!(out.contains("__wikilink:goku"), "placeholder href missing");
        assert!(
            !out.contains("[[goku]]"),
            "raw wikilink syntax should be replaced"
        );
        assert!(out.contains("[goku]"), "slug used as display text");
    }

    #[test]
    fn test_preprocess_wikilinks_custom_text() {
        let src = "[[goku|Son Goku]] is a Saiyan.";
        let out = preprocess_wikilinks(src);
        assert!(out.contains("__wikilink:goku"), "placeholder href missing");
        assert!(out.contains("Son Goku"), "custom display text missing");
        assert!(!out.contains("[["), "raw syntax should be gone");
    }

    #[test]
    fn test_preprocess_wikilinks_no_match() {
        let src = "Normal text without any links.";
        let out = preprocess_wikilinks(src);
        assert_eq!(out, src);
    }

    #[test]
    fn test_preprocess_wikilinks_unclosed() {
        let src = "Unclosed [[ bracket.";
        let out = preprocess_wikilinks(src);
        // Should preserve the `[[` literally and not corrupt the source
        assert_eq!(out, src);
    }

    #[test]
    fn test_preprocess_wikilinks_multiple() {
        let src = "See [[goku]] and [[vegeta|Vegeta's page]].";
        let out = preprocess_wikilinks(src);
        assert!(out.contains("__wikilink:goku"));
        assert!(out.contains("__wikilink:vegeta"));
        assert!(out.contains("Vegeta's page"));
    }

    #[test]
    fn test_preprocess_wikilinks_compiles() {
        // Preprocessed wikilinks should produce valid Typst that compiles
        let src = "See [[goku]] for the character.";
        let preprocessed = preprocess_wikilinks(src);
        let result = compile_typst(&preprocessed, &[], "", "/media");
        assert!(
            result.is_ok(),
            "Preprocessed wikilink failed to compile: {:?}",
            result.err()
        );
        let html = result.unwrap();
        assert!(
            html.contains("__wikilink:goku"),
            "placeholder href should survive compilation"
        );
        assert!(html.contains("goku"), "link text should be present");
    }

    #[test]
    fn test_basic_compilation() {
        let html = compile_typst("= Hello\nSome text", &[], "", "/media").unwrap();
        assert!(html.contains("Hello"));
        assert!(html.contains("Some text"));
    }

    #[test]
    fn test_import_sakka_helpers() {
        let source = r#"
#import "sakka.typ": youtube, web-img, accordion, sort-table

= Test

#youtube("dQw4w9WgXcQ")

#web-img("https://example.com/img.jpg", alt: "test")

#accordion("Click me")[Hidden content]

#sort-table(
  headers: ([Name], [Value]),
  (
    ([Alpha], [1]),
    ([Beta], [2]),
  ),
)
"#;
        let html = compile_typst(source, &[], "", "/media").unwrap();
        assert!(
            html.contains("youtube.com/embed/dQw4w9WgXcQ"),
            "youtube iframe missing"
        );
        assert!(html.contains("example.com/img.jpg"), "web-img missing");
        assert!(html.contains("<details"), "accordion missing");
        assert!(html.contains("<summary"), "accordion summary missing");
        assert!(
            html.contains("class=\"sortable\""),
            "sortable table class missing"
        );
        assert!(html.contains("<thead"), "thead missing");
        assert!(html.contains("<th"), "th missing");
        assert!(html.contains("<tbody"), "tbody missing");
    }

    #[test]
    fn test_sortable_table_with_footer() {
        let source = r#"
#import "sakka.typ": sort-table

#sort-table(
  headers: ([Item], [Price]),
  footer: ([Total], [€42]),
  (
    ([Widget], [€12]),
    ([Gadget], [€30]),
  ),
)
"#;
        let html = compile_typst(source, &[], "", "/media").unwrap();
        assert!(html.contains("<tfoot"), "tfoot missing");
    }

    #[test]
    fn test_youtube_url_extraction() {
        let source = r#"
#import "sakka.typ": youtube
#youtube("https://www.youtube.com/watch?v=dQw4w9WgXcQ")
"#;
        let html = compile_typst(source, &[], "", "/media").unwrap();
        assert!(
            html.contains("youtube.com/embed/dQw4w9WgXcQ"),
            "ID not extracted from full URL"
        );
    }

    #[test]
    fn test_web_img_with_caption() {
        let source = r#"
#import "sakka.typ": web-img
#web-img("https://example.com/photo.jpg", alt: "A photo", caption: [Photo credit])
"#;
        let html = compile_typst(source, &[], "", "/media").unwrap();
        assert!(html.contains("<figure"), "figure wrapper missing");
        assert!(html.contains("<figcaption"), "figcaption missing");
        assert!(html.contains("Photo credit"), "caption text missing");
    }

    // --- Adversarial input tests ---

    #[test]
    fn adversarial_deeply_nested_content() {
        // 200 levels of nested #box — should compile or error, not hang
        let depth = 200;
        let mut source = String::new();
        for _ in 0..depth {
            source.push_str("#box[");
        }
        source.push_str("inner");
        for _ in 0..depth {
            source.push(']');
        }

        let result = compile_typst(&source, &[], "", "/media");
        // We only care that it terminates — success or error is fine
        let _ = result;
    }

    #[test]
    fn adversarial_large_document() {
        // ~1MB of repeated text (within the 2MB API body limit)
        let line = "= Heading\nLorem ipsum dolor sit amet. ";
        let count = 1_000_000 / line.len();
        let source = line.repeat(count);

        let result = compile_typst(&source, &[], "", "/media");
        // Must terminate — success or error is acceptable
        let _ = result;
    }

    #[test]
    fn adversarial_invalid_syntax() {
        let source = "#let x = #let y = #let z = ))))[[[{{{}}}";
        let result = compile_typst(source, &[], "", "/media");
        assert!(result.is_err(), "Garbage input should produce an error");
    }

    #[test]
    fn adversarial_recursive_show_rule() {
        // A show rule that tries to trigger infinite expansion
        let source = r#"
#show heading: it => [
  == Recurse
  #it
]

= Start
"#;
        let result = compile_typst(source, &[], "", "/media");
        // Typst has its own recursion depth limits — should error, not hang
        let _ = result;
    }

    #[test]
    fn adversarial_huge_table() {
        // Table with 500 rows — produces large output from small input
        let mut source = String::from("#table(columns: 3,\n");
        for i in 0..500 {
            source.push_str(&format!("[R{}C1], [R{}C2], [R{}C3],\n", i, i, i));
        }
        source.push(')');

        let result = compile_typst(&source, &[], "", "/media");
        // Must terminate
        let _ = result;
    }

    #[test]
    fn adversarial_long_single_line() {
        // Single line with 100K characters
        let source = "a".repeat(100_000);
        let result = compile_typst(&source, &[], "", "/media");
        let _ = result;
    }

    #[test]
    fn adversarial_while_loop_bounded() {
        // Typst has while loops — test a large but bounded one
        let source = r#"
#let i = 0
#while i < 10000 {
  i = i + 1
}
Done: #i
"#;
        let result = compile_typst(source, &[], "", "/media");
        // Should terminate (bounded loop)
        assert!(result.is_ok(), "Bounded while loop should succeed");
    }

    #[test]
    fn adversarial_empty_input() {
        let result = compile_typst("", &[], "", "/media");
        // Empty input should succeed (produces empty HTML)
        assert!(result.is_ok(), "Empty input should compile");
    }

    #[test]
    fn adversarial_null_bytes() {
        let source = "Hello\0World\0\0\0";
        let result = compile_typst(source, &[], "", "/media");
        // Should not panic — error or success are both fine
        let _ = result;
    }

    #[test]
    fn adversarial_no_filesystem_read() {
        // The engine registers only the virtual `sakka.typ` + provided lib
        // sources (static resolver) — there is no filesystem or package
        // resolver. A document must not be able to `read()` host files, which
        // would be a host/cross-space file-disclosure vector if `preview` is
        // ever opened beyond admins. `Cargo.toml` exists in the crate dir at
        // test time, so a cwd-relative resolver would make this succeed — the
        // sandbox must make it fail.
        let result = compile_typst(
            "#let leaked = read(\"Cargo.toml\")\n#leaked",
            &[],
            "",
            "/media",
        );
        assert!(
            result.is_err(),
            "compile_typst must not resolve filesystem reads; got Ok"
        );
    }

    // --- Library import tests ---

    #[test]
    fn test_compile_with_lib_import() {
        let lib = vec![(
            "greetings.typ".to_string(),
            "#let greet(name) = [Hello, #name!]".to_string(),
        )];
        let source = r#"
#import "greetings.typ": greet
#greet("World")
"#;
        let html = compile_typst(source, &lib, "", "/media").unwrap();
        assert!(html.contains("Hello,"), "lib function output missing");
        assert!(html.contains("World"), "lib function arg missing");
    }

    #[test]
    fn test_compile_with_multiple_libs() {
        let libs = vec![
            (
                "utils.typ".to_string(),
                "#let shout(text) = [#upper(text)!]".to_string(),
            ),
            (
                "format.typ".to_string(),
                "#let bold-text(t) = [*#t*]".to_string(),
            ),
        ];
        let source = r#"
#import "utils.typ": shout
#import "format.typ": bold-text
#shout("hey")
#bold-text("important")
"#;
        let html = compile_typst(source, &libs, "", "/media").unwrap();
        assert!(html.contains("HEY"), "shout function didn't uppercase");
        assert!(html.contains("important"), "bold-text content missing");
    }

    #[test]
    fn test_lib_and_sakka_coexist() {
        let lib = vec![(
            "custom.typ".to_string(),
            "#let greeting() = [Custom hello]".to_string(),
        )];
        let source = r#"
#import "sakka.typ": youtube
#import "custom.typ": greeting
#greeting()
#youtube("abc123")
"#;
        let html = compile_typst(source, &lib, "", "/media").unwrap();
        assert!(html.contains("Custom hello"), "custom lib missing");
        assert!(
            html.contains("youtube.com/embed/abc123"),
            "sakka helper missing"
        );
    }

    // --- parse_exports tests ---

    #[test]
    fn test_parse_exports_basic() {
        let source = r#"
#let greet(name) = [Hello, #name!]
#let PI = 3.14159
Some body text
#let format-date(d) = { d }
"#;
        let exports = parse_exports(source);
        assert_eq!(exports, vec!["greet", "PI", "format-date"]);
    }

    #[test]
    fn test_parse_exports_ignores_indented() {
        let source = "#let top() = [ok]\n  #let indented() = [nope]\n#let also-top = 1\n";
        let exports = parse_exports(source);
        assert_eq!(exports, vec!["top", "also-top"]);
    }

    #[test]
    fn test_parse_exports_empty() {
        assert!(parse_exports("").is_empty());
        assert!(parse_exports("// just a comment\nSome text").is_empty());
    }

    #[test]
    fn test_parse_exports_with_hyphens_and_underscores() {
        let source = "#let my-func() = []\n#let my_other_func() = []\n";
        let exports = parse_exports(source);
        assert_eq!(exports, vec!["my-func", "my_other_func"]);
    }

    // --- #media() helper tests ---

    #[test]
    fn test_media_basic() {
        let source = r#"
#import "sakka.typ": media
#media("photo.jpg")
"#;
        let html = compile_typst(source, &[], "", "/media").unwrap();
        assert!(
            html.contains("src=\"/media/photo.jpg\""),
            "media src missing"
        );
        assert!(html.contains("loading=\"lazy\""), "lazy loading missing");
    }

    #[test]
    fn test_media_with_alt_and_caption() {
        let source = r#"
#import "sakka.typ": media
#media("scenic.png", alt: "A scenic view", caption: [Photo by Someone])
"#;
        let html = compile_typst(source, &[], "", "/media").unwrap();
        assert!(
            html.contains("src=\"/media/scenic.png\""),
            "media src missing"
        );
        assert!(html.contains("alt=\"A scenic view\""), "alt text missing");
        assert!(html.contains("<figure"), "figure wrapper missing");
        assert!(html.contains("<figcaption"), "figcaption missing");
        assert!(html.contains("Photo by Someone"), "caption text missing");
    }

    #[test]
    fn test_media_s3_base_url() {
        let source = r#"
#import "sakka.typ": media
#media("banner.jpg")
"#;
        let html = compile_typst(source, &[], "", "https://cdn.example.com").unwrap();
        assert!(
            html.contains("src=\"https://cdn.example.com/banner.jpg\""),
            "S3 CDN URL missing, got: {}",
            html
        );
    }

    #[test]
    fn test_media_trailing_slash_stripped() {
        let source = r#"
#import "sakka.typ": media
#media("img.png")
"#;
        // Trailing slash on media_base should not produce double slash
        let html = compile_typst(source, &[], "", "https://cdn.example.com/").unwrap();
        assert!(
            html.contains("src=\"https://cdn.example.com/img.png\""),
            "trailing slash should be stripped, got: {}",
            html
        );
    }

    #[test]
    fn test_media_url_passthrough() {
        let source = r#"
#import "sakka.typ": media
#media("https://example.com/photo.jpg", alt: "External")
"#;
        let html = compile_typst(source, &[], "", "/media").unwrap();
        assert!(
            html.contains("src=\"https://example.com/photo.jpg\""),
            "full URL should be used as-is, got: {}",
            html
        );
        assert!(
            !html.contains("/media/https"),
            "URL should not be prefixed with media base"
        );
    }

    #[test]
    fn test_web_img_delegates_to_media() {
        let source = r#"
#import "sakka.typ": web-img
#web-img("https://example.com/photo.jpg", alt: "A photo")
"#;
        let html = compile_typst(source, &[], "", "/media").unwrap();
        assert!(
            html.contains("src=\"https://example.com/photo.jpg\""),
            "web-img should delegate to media, got: {}",
            html
        );
    }

    // --- #media() video tests ---

    #[test]
    fn test_media_video_mp4() {
        let source = r#"
#import "sakka.typ": media
#media("clip.mp4")
"#;
        let html = compile_typst(source, &[], "", "/media").unwrap();
        assert!(html.contains("<video"), "should emit <video> tag");
        assert!(
            html.contains("src=\"/media/clip.mp4\""),
            "video src missing"
        );
        assert!(html.contains("controls"), "controls attr missing");
        assert!(html.contains("preload=\"metadata\""), "preload missing");
        assert!(!html.contains("<img"), "should NOT emit <img> for video");
    }

    #[test]
    fn test_media_video_webm_with_caption() {
        let source = r#"
#import "sakka.typ": media
#media("intro.webm", caption: [Opening scene])
"#;
        let html = compile_typst(source, &[], "", "/media").unwrap();
        assert!(html.contains("<video"), "should emit <video> tag");
        assert!(html.contains("<figure"), "figure wrapper missing");
        assert!(html.contains("<figcaption"), "figcaption missing");
        assert!(html.contains("Opening scene"), "caption text missing");
    }

    #[test]
    fn test_media_video_url_passthrough() {
        let source = r#"
#import "sakka.typ": media
#media("https://cdn.example.com/video.mp4")
"#;
        let html = compile_typst(source, &[], "", "/media").unwrap();
        assert!(html.contains("<video"), "should emit <video> for .mp4 URL");
        assert!(
            html.contains("src=\"https://cdn.example.com/video.mp4\""),
            "full video URL should be used as-is"
        );
    }

    #[test]
    fn test_media_image_not_confused_with_video() {
        let source = r#"
#import "sakka.typ": media
#media("photo.jpg")
"#;
        let html = compile_typst(source, &[], "", "/media").unwrap();
        assert!(html.contains("<img"), "jpg should emit <img>");
        assert!(!html.contains("<video"), "jpg should NOT emit <video>");
    }

    // --- #media() fit / height / scaling tests ---

    #[test]
    fn test_media_explicit_height() {
        let source = r#"
#import "sakka.typ": media
#media("hero.jpg", height: "400px")
"#;
        let html = compile_typst(source, &[], "", "/media").unwrap();
        assert!(
            html.contains("height:400px"),
            "height style missing, got: {}",
            html
        );
        assert!(
            html.contains("object-fit:cover"),
            "object-fit should be set with explicit height"
        );
    }

    #[test]
    fn test_media_fit_contain() {
        let source = r#"
#import "sakka.typ": media
#media("photo.jpg", fit: "contain", height: "300px")
"#;
        let html = compile_typst(source, &[], "", "/media").unwrap();
        assert!(
            html.contains("object-fit:contain"),
            "contain fit missing, got: {}",
            html
        );
    }

    #[test]
    fn test_media_fit_stretch() {
        let source = r#"
#import "sakka.typ": media
#media("photo.jpg", fit: "stretch", height: "200px")
"#;
        let html = compile_typst(source, &[], "", "/media").unwrap();
        // CSS uses "fill" for stretch semantics
        assert!(
            html.contains("object-fit:fill"),
            "stretch should map to fill, got: {}",
            html
        );
    }

    #[test]
    fn test_media_scaling_pixelated() {
        let source = r#"
#import "sakka.typ": media
#media("pixel-art.png", scaling: "pixelated")
"#;
        let html = compile_typst(source, &[], "", "/media").unwrap();
        assert!(
            html.contains("image-rendering:pixelated"),
            "pixelated rendering missing, got: {}",
            html
        );
    }

    #[test]
    fn test_media_default_no_object_fit() {
        let source = r#"
#import "sakka.typ": media
#media("photo.jpg")
"#;
        let html = compile_typst(source, &[], "", "/media").unwrap();
        // Default (width:100%, height:auto, fit:cover) should NOT emit object-fit
        assert!(
            !html.contains("object-fit"),
            "default should not include object-fit, got: {}",
            html
        );
    }

    #[test]
    fn test_typst_figure_with_media() {
        let source = r#"
#import "sakka.typ": media
#figure(media("photo.jpg"), caption: [A beautiful photo])
"#;
        let html = compile_typst(source, &[], "", "/media").unwrap();
        assert!(
            html.contains("src=\"/media/photo.jpg\""),
            "media src missing, got: {}",
            html
        );
        assert!(
            html.contains("A beautiful photo"),
            "caption missing, got: {}",
            html
        );
        assert!(
            html.contains("Figure"),
            "Typst figure numbering missing, got: {}",
            html
        );
    }

    #[test]
    fn test_media_native_typst_values() {
        let source = r#"
#import "sakka.typ": media
#media("photo.jpg", width: 60%, height: 300pt)
"#;
        let html = compile_typst(source, &[], "", "/media").unwrap();
        assert!(
            html.contains("width:60%"),
            "native ratio width missing, got: {}",
            html
        );
        assert!(
            html.contains("height:300pt"),
            "native length height missing, got: {}",
            html
        );
        assert!(
            html.contains("object-fit:cover"),
            "object-fit should be set with explicit height, got: {}",
            html
        );
    }

    #[test]
    fn test_media_native_auto_height() {
        let source = r#"
#import "sakka.typ": media
#media("photo.jpg", width: 100%)
"#;
        let html = compile_typst(source, &[], "", "/media").unwrap();
        assert!(
            html.contains("width:100%"),
            "native 100% width missing, got: {}",
            html
        );
        assert!(
            html.contains("height:auto"),
            "default auto height missing, got: {}",
            html
        );
        assert!(
            !html.contains("object-fit"),
            "no object-fit for default height, got: {}",
            html
        );
    }

    /// External @preview package imports must fail with a compile error —
    /// the package resolver is intentionally disabled to prevent untrusted
    /// code execution via the Typst registry.
    #[test]
    fn test_external_package_import_blocked() {
        let source = r#"#import "@preview/note-me:0.6.0": note
#note[Hello from a package!]"#;
        let result = compile_typst(source, &[], "", "/media");
        assert!(
            result.is_err(),
            "External package import should have been blocked"
        );
    }

    // --- Spoiler i18n tests ---

    #[test]
    fn test_spoiler_injects_labels_json() {
        let labels = r#"{"en":"Spoiler","ja":"ネタバレ"}"#;
        let source = r#"
#import "sakka.typ": spoiler
#spoiler[Secret content.]
"#;
        let html = compile_typst(source, &[], labels, "/media").unwrap();
        assert!(html.contains("sakka-spoiler"), "wrapper class missing");
        assert!(
            html.contains("data-labels"),
            "data-labels attribute missing"
        );
        assert!(
            html.contains("Spoiler"),
            "English label missing from data-labels"
        );
    }

    #[test]
    fn test_spoiler_explicit_label_overrides() {
        let labels = r#"{"en":"Default"}"#;
        let source = r#"
#import "sakka.typ": spoiler
#spoiler(label: "Custom label")[Hidden text.]
"#;
        let html = compile_typst(source, &[], labels, "/media").unwrap();
        assert!(
            html.contains("Custom label"),
            "explicit label should appear"
        );
        // data-labels still present on wrapper for JS
        assert!(
            html.contains("data-labels"),
            "data-labels should still be present"
        );
    }

    #[test]
    fn test_spoiler_empty_labels_json() {
        let source = r#"
#import "sakka.typ": spoiler
#spoiler[Content.]
"#;
        // Empty JSON — should still compile, label shows "…" placeholder
        let html = compile_typst(source, &[], "{}", "/media").unwrap();
        assert!(html.contains("sakka-spoiler"), "wrapper class missing");
    }

    #[test]
    fn test_spoiler_default_labels_json() {
        let labels = default_spoiler_labels_json();
        let parsed: std::collections::HashMap<String, String> =
            serde_json::from_str(&labels).unwrap();
        assert!(parsed.contains_key("en"), "must have English");
        assert!(parsed.contains_key("ja"), "must have Japanese");
        assert!(parsed.len() >= 10, "should have at least 10 languages");
    }

    #[test]
    fn test_spoiler_json_with_special_chars() {
        // JSON with quotes and backslashes must survive Typst string escaping
        let labels = r#"{"en":"Click \"here\" to reveal","fr":"Cliquez ici"}"#;
        let source = r#"
#import "sakka.typ": spoiler
#spoiler[Spoiled.]
"#;
        let html = compile_typst(source, &[], labels, "/media").unwrap();
        assert!(
            html.contains("sakka-spoiler"),
            "should compile with special chars"
        );
    }

    #[test]
    fn test_spoiler_block_style_with_labels() {
        let labels = r#"{"en":"NSFW"}"#;
        let source = r#"
#import "sakka.typ": spoiler
#spoiler(style: "block")[Sensitive content.]
"#;
        let html = compile_typst(source, &[], labels, "/media").unwrap();
        assert!(
            html.contains("sp-btn-dark"),
            "block style should have dark button"
        );
        assert!(html.contains("sakka-spoiler"), "wrapper should be present");
    }

    #[test]
    fn test_spoiler_redacted_emits_inline_span() {
        let source = r#"
#import "sakka.typ": spoiler
#spoiler(style: "redacted")[Secret text.]
"#;
        let html = compile_typst(source, &[], "{}", "/media").unwrap();
        assert!(html.contains("sp-redacted"), "should have redacted class");
        assert!(
            html.contains("sp-redacted-text"),
            "should have inner text span"
        );
        assert!(
            !html.contains("sakka-spoiler"),
            "redacted should NOT use block wrapper"
        );
        assert!(
            !html.contains("sp-toggle"),
            "redacted should NOT have checkbox"
        );
    }

    /// Regression: tinymist couldn't analyze sakka.typ because it uses html.elem()
    /// which tinymist's Typst analyzer doesn't support. The LSP stub replaces
    /// html.elem() with dummy bodies so tinymist can check function signatures.
    /// This test verifies the stub exports the same public functions as the real helpers.
    #[test]
    fn test_lsp_stub_has_matching_public_functions() {
        let real = SAKKA_HELPERS;
        let stub = SAKKA_HELPERS_LSP;

        // Extract only public function names (skip _private helpers and assignments)
        fn public_fns(src: &str) -> Vec<&str> {
            src.lines()
                .filter(|l| l.starts_with("#let ") && l.contains('('))
                .map(|l| {
                    l.trim_start_matches("#let ")
                        .split('(')
                        .next()
                        .unwrap()
                        .trim()
                })
                .filter(|name| !name.starts_with('_') && !name.contains('='))
                .collect()
        }

        let real_fns = public_fns(real);
        let stub_fns = public_fns(stub);

        assert_eq!(
            real_fns, stub_fns,
            "LSP stub public functions must match real helpers.\n  Real: {:?}\n  Stub: {:?}",
            real_fns, stub_fns
        );
    }

    /// The LSP stub must NOT call html.elem() in code — that's the whole point.
    /// Comments mentioning html.elem are fine.
    #[test]
    fn test_lsp_stub_does_not_call_html_elem() {
        let stub = SAKKA_HELPERS_LSP;
        for line in stub.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("//") {
                continue;
            }
            assert!(
                !trimmed.contains("html.elem"),
                "LSP stub code line must not call html.elem: {}",
                trimmed
            );
        }
    }
