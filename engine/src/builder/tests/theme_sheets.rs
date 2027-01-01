//! What a child theme with its own `static/style.css` publishes: which sheets
//! it gets, where they rank, and that no stylesheet can abort a build.

use super::*;

/// A project with the base theme and a child `mine` as the default theme, whose
/// `static/style.css` is `css`.
fn project_with_child(tmp: &TempDir, css: &str) -> PathBuf {
    fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"https://example.com\"\ndefault_theme = \"mine\"\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let child = tmp.path().join("themes/mine");
    fs::create_dir_all(child.join("static")).unwrap();
    fs::write(child.join("theme.toml"), "inherits = \"vanilla-base\"\n").unwrap();
    fs::write(child.join("static/style.css"), css).unwrap();
    child
}

/// Run the command-line build of `project` on a 1 MiB stack, the size of a
/// Windows main thread, and return the published `style.css`. A stack overflow
/// aborts the whole test run: it cannot be caught.
fn build_on_small_stack(project: &Path) -> String {
    let project = project.to_owned();
    std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(move || {
            let out = project.join("public");
            crate::builder::build(
                &project,
                &out,
                false,
                &Default::default(),
                "{}",
                &Default::default(),
                &[],
                None,
                true,
                None,
                &Default::default(),
            )
            .unwrap();
            let snapshot = crate::publication::Snapshot::open(&out).unwrap();
            fs::read_to_string(snapshot.path().join("static/style.css")).unwrap()
        })
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn an_import_chain_too_deep_publishes_unbundled_and_the_site_builds() {
    let tmp = TempDir::new().unwrap();
    let child = project_with_child(
        &tmp,
        "@import \"f0.css\" layer(a);\n.mine-rule { color: red; }\n",
    );
    for i in 0..300 {
        fs::write(
            child.join(format!("static/f{i}.css")),
            format!(
                "@import \"f{}.css\" layer(a);\n.r{i} {{ color: red; }}\n",
                i + 1
            ),
        )
        .unwrap();
    }
    fs::write(child.join("static/f300.css"), ".end { color: red; }\n").unwrap();

    let css = build_on_small_stack(tmp.path());
    assert!(css.contains("@import"), "the imports stay for the browser");
    assert!(css.contains(".mine-rule"));
}

fn nested_media(depth: usize) -> String {
    format!(
        "{}.deep {{ color: red; }}{}",
        "@media screen {".repeat(depth),
        "}".repeat(depth)
    )
}

fn nested_calc(depth: usize) -> String {
    format!(
        ".deep {{ width: {}x{}; }}",
        "calc(".repeat(depth),
        ")".repeat(depth)
    )
}

#[test]
fn a_theme_with_calc_nested_24_deep_builds_and_stays_unminified() {
    let tmp = TempDir::new().unwrap();
    project_with_child(
        &tmp,
        &format!("{}\n.mine-rule {{ color: red; }}\n", nested_calc(24)),
    );

    let css = build_on_small_stack(tmp.path());
    assert!(css.contains(&nested_calc(24)), "left as written");
    assert!(
        css.contains(".mine-rule { color: red; }"),
        "left unminified"
    );
}

/// A mismatched `)` keeps nothing from nesting: the parser recovers from it and
/// carries on inside the block.
#[test]
fn a_theme_with_mismatched_closers_builds_and_stays_unminified() {
    let tmp = TempDir::new().unwrap();
    let deep = "a{);".repeat(5000);
    project_with_child(&tmp, &deep);

    let css = build_on_small_stack(tmp.path());
    assert!(css.contains(&deep), "left as written");
}

#[test]
fn a_theme_past_the_parser_limits_builds_and_stays_unminified() {
    let tmp = TempDir::new().unwrap();
    project_with_child(
        &tmp,
        &format!("{}\n.mine-rule {{ color: red; }}\n", nested_media(1000)),
    );

    let css = build_on_small_stack(tmp.path());
    assert!(
        css.contains(".mine-rule { color: red; }"),
        "left unminified"
    );
    assert!(css.contains(&nested_media(1000)), "left as written");
}

/// The deepest stylesheet still parsed, and the deepest import chain still
/// bundled, fit the stack of the command-line build in a debug build too.
#[test]
fn the_deepest_stylesheet_allowed_builds_minified() {
    let tmp = TempDir::new().unwrap();
    let child = project_with_child(&tmp, "@import \"f0.css\" layer(a);\n");
    let last = sakka_css::imports::MAX_IMPORT_DEPTH - 1;
    for i in 0..last {
        fs::write(
            child.join(format!("static/f{i}.css")),
            format!("@import \"f{}.css\" layer(a);\n", i + 1),
        )
        .unwrap();
    }
    fs::write(child.join(format!("static/f{last}.css")), nested_media(15)).unwrap();

    let css = build_on_small_stack(tmp.path());
    assert!(css.contains(".deep{color:red}"), "minified");
    assert!(!css.contains("@import"), "bundled");
}

#[tokio::test]
async fn custom_css_past_the_parser_limits_builds() {
    for code in [nested_media(1000), nested_calc(24)] {
        custom_css_is_published(&code).await;
    }
}

async fn custom_css_is_published(code: &str) {
    let tmp = TempDir::new().unwrap();
    project_with_child(&tmp, ".mine-rule { color: red; }\n");
    let pool = sakka_db::test_support::pool().await;
    let snippets = serde_json::json!([{
        "id": "deep", "name": "Deep", "type": "css", "enabled": true, "sort_order": 0,
        "code": code,
    }]);
    sakka_db::settings::set(
        &pool,
        sakka_db::settings::SITE_CUSTOM_SNIPPETS,
        &snippets.to_string(),
    )
    .await
    .unwrap();

    let out = tmp.path().join("public");
    crate::builder::BuildQueue::new(tmp.path().to_path_buf(), out.clone(), pool)
        .build()
        .await
        .unwrap();

    let snapshot = crate::publication::Snapshot::open(&out).unwrap();
    let css = fs::read_to_string(snapshot.path().join("static/style.css")).unwrap();
    assert!(css.contains(code), "the snippet is published");
}

/// Publish `mine` and its parents into a temporary folder.
fn publish_child(tmp: &TempDir) -> String {
    let out = tmp.path().join("out");
    copy_theme_static_assets(
        &tmp.path().join("themes"),
        &out,
        "mine",
        &["mine", "vanilla-base"],
    )
    .unwrap();
    fs::read_to_string(out.join("static/style.css")).unwrap()
}

/// Rules from a local import with no layer used to lose to the token sheet.
/// Left outside every layer they would beat tokens, settings and saved edits.
#[test]
fn an_unlayered_local_import_loses_to_the_tokens() {
    let tmp = TempDir::new().unwrap();
    let child = project_with_child(
        &tmp,
        "@import url(\"over.css\");\n.mine-rule { color: red; }\n",
    );
    fs::write(
        child.join("static/over.css"),
        "@import url(\"nested.css\");\n:root { --accent: #010203; }\n",
    )
    .unwrap();
    fs::write(
        child.join("static/nested.css"),
        ".nested-rule { color: red; }\n",
    )
    .unwrap();
    fs::write(
        child.join("tokens.json"),
        r##"{ "color": { "accent": { "$type": "color", "$value": "#c0ffee", "$extensions": { "sakka": { "cssVar": "--accent" } } } } }"##,
    )
    .unwrap();

    let css = publish_child(&tmp);
    assert!(!css.contains("@import"), "inlined:\n{css}");
    for rule in ["--accent: #010203", ".nested-rule"] {
        assert_eq!(
            super::stylesheet_order::outermost_block(&css, rule).as_deref(),
            Some("@layer theme"),
            "{rule}"
        );
    }
    assert!(
        !css.contains("theme.theme") && !css.contains("@layer theme {\n@layer theme"),
        "a nested import joins its parent's layer:\n{css}"
    );
    assert_eq!(
        super::stylesheet_order::outermost_block(&css, "--accent: #c0ffee").as_deref(),
        Some("@layer sakka-tokens")
    );
}

/// A remote stylesheet with no layer cannot be inlined; the browser ranks what
/// it loads by the layer on the statement, conditions after it.
#[test]
fn an_unlayered_remote_import_gets_the_theme_layer() {
    let tmp = TempDir::new().unwrap();
    project_with_child(
        &tmp,
        "@import url(\"https://fonts.example/a.css\");\n\
         @import \"https://fonts.example/b.css\" supports(display: grid) screen;\n\
         @import url(\"https://fonts.example/c.css\") layer(mine);\n\
         .mine-rule { color: red; }\n",
    );

    let css = publish_child(&tmp);
    for statement in [
        "@import url(\"https://fonts.example/a.css\") layer(theme);",
        "@import \"https://fonts.example/b.css\" layer(theme) supports(display: grid) screen;",
        "@import url(\"https://fonts.example/c.css\") layer(mine);",
    ] {
        assert!(css.contains(statement), "{statement} in:\n{css}");
    }
}

/// When bundling fails the browser resolves the imports, and they must rank
/// with the theme all the same.
#[test]
fn an_unlayered_import_keeps_the_theme_layer_when_published_unbundled() {
    let tmp = TempDir::new().unwrap();
    let child = project_with_child(
        &tmp,
        "@import url(\"over.css\");\n@import url(\"gone.css\") layer(mine);\n",
    );
    fs::write(
        child.join("static/over.css"),
        ":root { --accent: #010203; }\n",
    )
    .unwrap();

    let css = publish_child(&tmp);
    assert!(
        css.contains("@import url(\"over.css\") layer(theme);"),
        "{css}"
    );
    assert!(
        css.contains("@import url(\"gone.css\") layer(mine);"),
        "{css}"
    );
}

/// The text of a sheet of the base theme, as the build inlines it.
fn base_sheet(tmp: &TempDir, name: &str) -> String {
    let path = tmp.path().join("themes/vanilla-base/static").join(name);
    fs::read_to_string(path).unwrap()
}

const CONTACT_ICONS: &str = "contact-icons.css";
const CARD_ANIMATIONS: &str = "card-animations.css";
const HIGHLIGHT: &str = "highlight.min.css";

fn write_template(theme_dir: &Path, name: &str) {
    fs::write(theme_dir.join(name), "<!-- the theme's own template -->").unwrap();
}

/// These sheets were linked by the base theme's templates. A child with its own
/// stylesheet that inherits those templates must still get them.
#[test]
fn a_child_with_its_own_stylesheet_keeps_the_sheets_its_templates_linked() {
    let tmp = TempDir::new().unwrap();
    project_with_child(&tmp, ".mine-rule { color: red; }\n");

    let css = publish_child(&tmp);
    for sheet in [CONTACT_ICONS, CARD_ANIMATIONS, HIGHLIGHT] {
        let text = base_sheet(&tmp, sheet);
        assert_eq!(css.matches(&text).count(), 1, "{sheet} once");
        assert!(
            css.find(".mine-rule").unwrap() < css.find(&text).unwrap(),
            "{sheet} after the theme's own rules, as its link came after style.css"
        );
    }
    for rule in [".contact-icon {", "@keyframes fx-drift", ".hljs{"] {
        assert_eq!(
            super::stylesheet_order::outermost_block(&css, rule).as_deref(),
            Some("@layer theme"),
            "{rule}"
        );
    }
}

/// A theme that overrides the template decided about the link itself, and
/// forcing the sheet could override its own rules.
#[test]
fn a_child_with_its_own_template_gets_no_sheet_that_template_linked() {
    let tmp = TempDir::new().unwrap();
    let child = project_with_child(&tmp, ".mine-rule { color: red; }\n");
    write_template(&child, "base.html");

    let css = publish_child(&tmp);
    assert!(!css.contains(&base_sheet(&tmp, CONTACT_ICONS)));
    assert!(!css.contains(&base_sheet(&tmp, CARD_ANIMATIONS)));
    assert!(css.contains(&base_sheet(&tmp, HIGHLIGHT)));

    // Either of the two templates that linked the highlight sheet keeps it.
    write_template(&child, "post.html");
    assert!(publish_child(&tmp).contains(&base_sheet(&tmp, HIGHLIGHT)));
    write_template(&child, "wiki_page.html");
    assert!(!publish_child(&tmp).contains(&base_sheet(&tmp, HIGHLIGHT)));
}

/// An override in a parent between the theme and the base counts as well.
#[test]
fn a_template_from_a_parent_between_counts_as_an_override() {
    let tmp = TempDir::new().unwrap();
    let child = project_with_child(&tmp, ".mine-rule { color: red; }\n");
    fs::write(child.join("theme.toml"), "inherits = \"middle\"\n").unwrap();
    let middle = tmp.path().join("themes/middle");
    fs::create_dir_all(&middle).unwrap();
    fs::write(middle.join("theme.toml"), "inherits = \"vanilla-base\"\n").unwrap();
    write_template(&middle, "base.html");

    let css = publish_child(&tmp);
    assert!(!css.contains(&base_sheet(&tmp, CONTACT_ICONS)));
    assert!(css.contains(&base_sheet(&tmp, HIGHLIGHT)));
}

#[test]
fn a_sheet_the_entry_already_imports_is_not_added_twice() {
    let tmp = TempDir::new().unwrap();
    project_with_child(
        &tmp,
        "@import url(\"./highlight.min.css\") layer(theme);\n.mine-rule { color: red; }\n",
    );

    let css = publish_child(&tmp);
    assert_eq!(css.matches(&base_sheet(&tmp, HIGHLIGHT)).count(), 1);
    assert_eq!(css.matches(&base_sheet(&tmp, CONTACT_ICONS)).count(), 1);
}

/// The sheet's link came after `style.css`, so at equal specificity it won.
#[test]
fn an_equally_specific_rule_of_the_child_loses_to_the_sheet() {
    let tmp = TempDir::new().unwrap();
    project_with_child(&tmp, ".hljs { color: rgb(1, 2, 3); }\n");

    let css = publish_child(&tmp);
    let own = css.find(".hljs { color: rgb(1, 2, 3); }").unwrap();
    assert!(own < css.find(&base_sheet(&tmp, HIGHLIGHT)).unwrap());
    assert_eq!(
        super::stylesheet_order::outermost_block(&css, ".hljs { color: rgb(1, 2, 3); }").as_deref(),
        Some("@layer theme")
    );
}

/// The child's copy of a sheet wins, as any child file does, and its relative
/// URLs name the same files: the sheet and the stylesheet share a folder.
#[test]
fn a_sheet_the_child_overrides_is_added_as_the_child_wrote_it() {
    let tmp = TempDir::new().unwrap();
    let child = project_with_child(&tmp, ".mine-rule { color: red; }\n");
    let own = ".hljs { background: url(images/code.png); }\n";
    fs::write(child.join("static").join(HIGHLIGHT), own).unwrap();

    let css = publish_child(&tmp);
    assert!(css.contains(own), "{css}");
    assert!(!css.contains(&base_sheet(&tmp, HIGHLIGHT)));
}

#[test]
fn a_stylesheet_published_unbundled_still_gets_the_sheets() {
    let tmp = TempDir::new().unwrap();
    project_with_child(
        &tmp,
        "@import url(\"highlight.min.css\") layer(theme);\n@import url(\"gone.css\") layer(theme);\n",
    );

    let css = publish_child(&tmp);
    assert!(css.contains("@import url(\"gone.css\") layer(theme);"));
    assert!(css.contains(&base_sheet(&tmp, CONTACT_ICONS)));
    assert!(
        !css.contains(&base_sheet(&tmp, HIGHLIGHT)),
        "the browser still loads the one the entry imports"
    );
}

/// A theme with no parent has none of these sheets to add.
#[test]
fn a_theme_without_the_base_theme_gets_nothing_added() {
    let tmp = TempDir::new().unwrap();
    let theme = tmp.path().join("themes/alone");
    fs::create_dir_all(theme.join("static")).unwrap();
    fs::write(theme.join("static/style.css"), ".alone { color: red; }\n").unwrap();
    // The chain holds the sheet, and a template of the name that used to link it.
    fs::write(
        theme.join("static/contact-icons.css"),
        ".contact-icon { color: red; }\n",
    )
    .unwrap();
    write_template(&theme, "base.html");
    let out = tmp.path().join("out");

    copy_theme_static_assets(&tmp.path().join("themes"), &out, "alone", &["alone"]).unwrap();

    let css = fs::read_to_string(out.join("static/style.css")).unwrap();
    assert!(!css.contains(".contact-icon"), "{css}");
}

/// The templates that link no sheet the build would add, so a child's stylesheet
/// declares what it writes and nothing else.
fn override_linking_templates(child: &Path) {
    for template in ["base.html", "post.html", "wiki_page.html"] {
        write_template(child, template);
    }
}

fn layer_order_statement(names: &[&str]) -> String {
    format!("@layer {};", names.join(", "))
}

/// Layers rank in the order first named. A stylesheet that does not name `theme`
/// would leave it to whatever comes later, after the settings.
#[test]
fn the_published_stylesheet_starts_with_the_layer_order() {
    let tmp = TempDir::new().unwrap();
    let child = project_with_child(&tmp, "/* no rules */\n");
    override_linking_templates(&child);

    let css = publish_child(&tmp);
    let order = layer_order_statement(&sakka_css::layering::LAYER_ORDER);
    assert_eq!(
        order,
        "@layer theme, sakka-tokens, sakka-settings, sakka-reader;"
    );
    assert!(css.starts_with(&order), "{css}");
}

#[test]
fn the_base_theme_declares_the_same_layer_order_first() {
    let tmp = TempDir::new().unwrap();
    project_with_child(&tmp, "");

    let out = tmp.path().join("out");
    copy_theme_static_assets(
        &tmp.path().join("themes"),
        &out,
        "vanilla-base",
        &["vanilla-base"],
    )
    .unwrap();
    let css = fs::read_to_string(out.join("static/style.css")).unwrap();
    let order = layer_order_statement(&sakka_css::layering::LAYER_ORDER);
    assert_eq!(css.matches(&order).count(), 1, "not declared twice");
    assert!(
        css[css.find("*/").unwrap() + 2..]
            .trim_start()
            .starts_with(&order)
    );
}

/// `@charset` must stay the first thing in a file.
#[test]
fn the_layer_order_follows_a_charset_and_precedes_imports() {
    let tmp = TempDir::new().unwrap();
    project_with_child(
        &tmp,
        "@charset \"utf-8\";\n@import url(\"https://fonts.example/a.css\");\n",
    );

    let css = publish_child(&tmp);
    let charset = css.find("@charset").unwrap();
    let order = css
        .find(&layer_order_statement(&sakka_css::layering::LAYER_ORDER))
        .unwrap();
    assert_eq!(charset, 0, "{css}");
    assert!(order < css.find("@import").unwrap(), "{css}");
}

#[test]
fn anonymous_layers_of_the_child_stay_below_tokens_and_settings() {
    let tmp = TempDir::new().unwrap();
    let child = project_with_child(
        &tmp,
        "@import \"p.css\" layer;\n@layer { :root { --from-block: 1 } }\n",
    );
    fs::write(child.join("static/p.css"), ":root { --from-import: 1 }\n").unwrap();

    let css = build_on_small_stack(tmp.path());
    let order = "@layer theme,sakka-tokens,sakka-settings,sakka-reader;";
    assert!(css.starts_with(order), "{}", &css[..120]);
    assert!(
        css.contains("@layer theme{:root{--from-import:1}}"),
        "{css}"
    );
    assert!(
        css.contains("@layer theme{@layer{:root{--from-block:1}}}"),
        "{css}"
    );
}

/// A layer the child names itself ranks below tokens and settings today.
/// Naming the fixed order ahead of it would lift it above them all.
#[test]
fn a_layer_of_the_child_stays_below_tokens_and_settings() {
    const REST: [&str; 3] = ["sakka-tokens", "sakka-settings", "sakka-reader"];
    let order = |first: &str, second: &str| {
        layer_order_statement(&[&[first, second], REST.as_slice()].concat())
    };
    for (written, expected) in [
        (
            "@layer mine { .a { color: red; } }\n",
            order("mine", "theme"),
        ),
        (
            "@layer reset, theme;\n@layer reset { .a { color: red; } }\n",
            order("reset", "theme"),
        ),
        (
            "@import url(\"https://x.example/a.css\") layer(vendor.fonts);\n.a { color: red; }\n",
            order("vendor", "theme"),
        ),
        (
            ".a { color: red; }\n@layer mine { .b { color: red; } }\n",
            order("theme", "mine"),
        ),
    ] {
        let tmp = TempDir::new().unwrap();
        let child = project_with_child(&tmp, written);
        override_linking_templates(&child);
        let css = publish_child(&tmp);
        assert!(css.starts_with(&expected), "{written}:\n{css}");
    }
}

/// A byte order mark, as some Windows editors write, is not CSS. Left in place
/// it became part of the first selector, and the minifier dropped all the rules.
#[test]
fn a_byte_order_mark_does_not_lose_the_rules_of_a_theme() {
    let tmp = TempDir::new().unwrap();
    let child = project_with_child(
        &tmp,
        "\u{feff}@import url(\"part.css\") layer(theme);\n.mine-rule { color: red; }\n",
    );
    fs::write(
        child.join("static/part.css"),
        "\u{feff}.part-rule { color: red; }\n",
    )
    .unwrap();
    fs::write(
        child.join("identity.css"),
        "\u{feff}.skin-rule { color: red; }\n",
    )
    .unwrap();

    let css = build_on_small_stack(tmp.path());
    assert!(!css.contains('\u{feff}'), "{css}");
    for rule in [
        ".mine-rule{color:red}",
        ".part-rule{color:red}",
        ".skin-rule{color:red}",
    ] {
        assert!(css.contains(rule), "{rule}");
    }
}

#[tokio::test]
async fn a_byte_order_mark_does_not_reach_a_custom_snippet() {
    let pool = sakka_db::test_support::pool().await;
    let snippets = serde_json::json!([{
        "id": "bom", "name": "Bom", "type": "css", "enabled": true, "sort_order": 0,
        "code": "\u{feff}.snippet-rule { color: red; }",
    }]);
    sakka_db::settings::set(
        &pool,
        sakka_db::settings::SITE_CUSTOM_SNIPPETS,
        &snippets.to_string(),
    )
    .await
    .unwrap();

    let (css, _) = crate::builder::enrichment::resolve_custom_snippets(&pool, false)
        .await
        .unwrap();
    assert!(css.contains(".snippet-rule"), "{css}");
    assert!(!css.contains('\u{feff}'), "{css}");
}

/// tokio hands a file's write to its blocking pool and `write_all` returns at
/// once, so a file dropped without a flush can still have that write queued. The
/// pool's one thread is held here, after the open and before the write, which
/// makes that gap last until the test has looked at the file.
#[test]
fn custom_css_is_in_the_file_when_the_append_returns() {
    let tmp = TempDir::new().unwrap();
    let style = tmp.path().join("static/style.css");
    fs::create_dir_all(style.parent().unwrap()).unwrap();
    fs::write(&style, "").unwrap();

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    runtime.block_on(async {
        let append = crate::builder::enrichment::append_custom_css(tmp.path(), ".mine {}");
        tokio::pin!(append);
        let first_poll =
            std::future::poll_fn(|cx| std::task::Poll::Ready(append.as_mut().poll(cx))).await;
        // On a busy machine the blocking call can end before the first poll.
        if let std::task::Poll::Ready(result) = first_poll {
            result.unwrap();
            assert!(
                fs::read_to_string(&style).unwrap().contains(".mine {}"),
                "the append returned with its write still queued"
            );
            return;
        }

        let (release, released) = std::sync::mpsc::channel::<()>();
        let held = tokio::task::spawn_blocking(move || released.recv());

        let returned =
            tokio::time::timeout(std::time::Duration::from_millis(500), &mut append).await;
        if returned.is_ok() {
            assert!(
                fs::read_to_string(&style).unwrap().contains(".mine {}"),
                "the append returned with its write still queued"
            );
        }

        release.send(()).unwrap();
        held.await.unwrap().unwrap();
        if returned.is_err() {
            append.await.unwrap();
        }
    });
    assert!(fs::read_to_string(&style).unwrap().contains(".mine {}"));
}

/// A browser skips `<!--` and `-->` between top-level rules, so a rule between
/// them applies. Inside the block a loose rule goes into, it would not.
#[test]
fn a_rule_between_html_comment_markers_is_published() {
    let tmp = TempDir::new().unwrap();
    project_with_child(&tmp, "<!-- .t1 { color: rgb(3,3,3) } -->\n");

    let css = build_on_small_stack(tmp.path());

    assert!(css.contains(".t1"), "{css}");
    assert!(css.contains("@layer theme{.t1{color:"), "{css}");
}

#[test]
fn an_import_after_an_html_comment_marker_is_inlined() {
    let tmp = TempDir::new().unwrap();
    let child = project_with_child(&tmp, "<!-- @import \"a.css\"; -->\n");
    fs::write(
        child.join("static/a.css"),
        "<!-- .t2 { color: rgb(4,4,4) } -->\n",
    )
    .unwrap();

    let css = build_on_small_stack(tmp.path());

    assert!(css.contains("@layer theme{.t2{color:"), "{css}");
}

#[test]
fn a_rule_between_html_comment_markers_in_a_once_linked_sheet_is_published() {
    let tmp = TempDir::new().unwrap();
    let child = project_with_child(&tmp, ".mine-rule { color: red; }\n");
    fs::write(
        child.join("static/contact-icons.css"),
        "<!-- .t3 { color: rgb(5,5,5) } -->\n",
    )
    .unwrap();

    let css = build_on_small_stack(tmp.path());

    assert!(css.contains("@layer theme{.t3{color:"), "{css}");
}
