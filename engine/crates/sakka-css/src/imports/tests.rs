use super::*;

use std::collections::HashMap;

fn files(entries: &[(&str, &str)]) -> HashMap<String, String> {
    entries
        .iter()
        .map(|(path, css)| ((*path).to_owned(), (*css).to_owned()))
        .collect()
}

fn bundle(css: &str, entries: &[(&str, &str)]) -> Result<String, ImportError> {
    let files = files(entries);
    inline_local_imports(css, "theme", &|path| files.get(path).cloned())
}

#[test]
fn inlines_a_layered_local_import() {
    let css =
        "@layer theme;\n@import url(\"interactions.css\") layer(theme);\n.page { color: red; }\n";
    let out = bundle(css, &[("interactions.css", ".lightbox { inset: 0; }")]).unwrap();
    assert_eq!(
        out,
        "@layer theme;\n@layer theme {\n.lightbox { inset: 0; }\n}\n.page { color: red; }\n"
    );

    // The bare string form is the same import.
    let out = bundle(
        "@import \"interactions.css\" layer(theme);",
        &[("interactions.css", ".lightbox{}")],
    )
    .unwrap();
    assert_eq!(out, "@layer theme {\n.lightbox{}\n}");
    assert_eq!(
        sanity_parse(&out),
        1,
        "the bundle parses as one layer block"
    );
}

#[test]
fn inlines_nested_imports_in_order() {
    let css = "@layer theme;\n\
               @import url(\"style/base.css\") layer(theme);\n\
               @import url('style/cards.css') layer(theme);\n";
    let out = bundle(
        css,
        &[
            (
                "style/base.css",
                "/* base */\n@import url(\"reset.css\") layer(reset);\n:root { --a: 1; }",
            ),
            ("style/reset.css", "* { margin: 0; }"),
            ("style/cards.css", ".card { --b: 2; }"),
        ],
    )
    .unwrap();
    assert_eq!(
        out,
        "@layer theme;\n\
         @layer theme {\n/* base */\n@layer reset {\n* { margin: 0; }\n}\n:root { --a: 1; }\n}\n\
         @layer theme {\n.card { --b: 2; }\n}\n"
    );
    let reset = out.find("margin: 0").unwrap();
    let root = out.find("--a: 1").unwrap();
    let card = out.find("--b: 2").unwrap();
    assert!(reset < root && root < card, "rules keep their source order");
}

#[test]
fn leaves_remote_imports_alone() {
    let remote = "@import url(\"https://fonts.example/inter.css\") layer(theme);\n\
                  @import url(\"/static/root.css\") layer(theme);\n\
                  @import url(\"print.css\") layer(theme) print;\n\
                  body { color: red; }";
    let out = bundle(remote, &[("print.css", "never { read: 2 }")]).unwrap();
    assert_eq!(out, remote, "remote, rooted and media imports stay");

    // A local import before a kept one stays an import too: inlining it would
    // put a block before an @import, which browsers then ignore.
    let mixed = "@import url(\"local.css\") layer(theme);\n\
                 @import url(\"https://fonts.example/inter.css\") layer(theme);\n\
                 @import url(\"late.css\") layer(theme);\n";
    let out = bundle(mixed, &[("local.css", ".local{}"), ("late.css", ".late{}")]).unwrap();
    assert_eq!(
        out,
        "@import url(\"local.css\") layer(theme);\n\
         @import url(\"https://fonts.example/inter.css\") layer(theme);\n\
         @layer theme {\n.late{}\n}\n"
    );

    // Imports after the first rule are not imports at all; leave them.
    let late = "body{}\n@import url(\"x.css\") layer(theme);";
    assert_eq!(bundle(late, &[("x.css", ".x{}")]).unwrap(), late);
}

/// Rules outside every layer would beat all the layered sheets of a page, so an
/// import with no layer of its own takes the default one.
#[test]
fn an_unlayered_local_import_takes_the_default_layer() {
    let out = bundle(
        "@import url(\"over.css\");\n.page{}",
        &[("over.css", ":root{--a:1}")],
    )
    .unwrap();
    assert_eq!(out, "@layer theme {\n:root{--a:1}\n}\n.page{}");
}

#[test]
fn an_anonymous_import_takes_the_default_layer() {
    assert_eq!(
        bundle("@import \"a.css\" layer;\n", &[("a.css", ".a {}")]).unwrap(),
        "@layer theme {\n.a {}\n}\n"
    );
    // Left as an import, the bare keyword gives way to the layer.
    for (css, layered) in [
        (
            "@import \"https://x.example/a.css\" layer;",
            "@import \"https://x.example/a.css\" layer(theme);",
        ),
        (
            "@import \"a.css\" LAYER print;",
            "@import \"a.css\" layer(theme) print;",
        ),
    ] {
        assert_eq!(bundle(css, &[]).unwrap(), layered);
        assert_eq!(layer_unlayered_imports(css, "theme"), layered);
    }
}

/// A comment in the statement changes nothing about what it asks for.
#[test]
fn comments_in_an_import_are_skipped() {
    for css in [
        "@import url(\"a.css\") /* c */;",
        "@import /* c */ \"a.css\";",
        "@import /* c */ url(a.css) /* d */ ;",
        "@import url( \"a.css\" /* c */ );",
        "@import \"a.css\" /* c */ layer /* d */;",
        "@import \"a.css\" /* ; ) */ layer(/* c */ theme /* d */);",
    ] {
        assert_eq!(
            bundle(css, &[("a.css", ".a {}")]).unwrap(),
            "@layer theme {\n.a {}\n}",
            "{css}"
        );
    }
    let kept = "@import \"https://x.example/a.css\" /* c */;";
    assert_eq!(
        bundle(kept, &[]).unwrap(),
        "@import \"https://x.example/a.css\" layer(theme) /* c */;"
    );
    let conditional = "@import \"a.css\" /* c */ layer(y) /* d */ print;";
    assert_eq!(bundle(conditional, &[]).unwrap(), conditional);
    assert_eq!(
        local_import_paths("@import /* c */ \"a.css\";", "style.css"),
        ["a.css"]
    );
}

/// A nested import with no layer ranks with the file that holds it, as in a
/// browser. Wrapping it again would make a sublayer that ranks below its parent.
#[test]
fn a_nested_unlayered_import_joins_the_enclosing_layer() {
    let files = [("a.css", "@import \"b.css\";\n.a{}"), ("b.css", ".b{}")];
    assert_eq!(
        bundle("@import \"a.css\";", &files).unwrap(),
        "@layer theme {\n.b{}\n.a{}\n}"
    );
    assert_eq!(
        bundle("@import \"a.css\" layer(mine);", &files).unwrap(),
        "@layer mine {\n.b{}\n.a{}\n}"
    );
}

#[test]
fn a_kept_import_with_no_layer_gets_the_default_layer_before_its_conditions() {
    for (written, expected) in [
        (
            "@import url(\"https://x.example/a.css\");",
            "@import url(\"https://x.example/a.css\") layer(theme);",
        ),
        (
            "@import \"https://x.example/a.css\" print;",
            "@import \"https://x.example/a.css\" layer(theme) print;",
        ),
        (
            "@import url(https://x.example/a.css) supports(display: grid) screen and (width > 1px);",
            "@import url(https://x.example/a.css) layer(theme) supports(display: grid) screen and (width > 1px);",
        ),
        (
            "@import url(/root.css);",
            "@import url(/root.css) layer(theme);",
        ),
        // A local file with a condition stays an import too.
        (
            "@import \"a.css\" print;",
            "@import \"a.css\" layer(theme) print;",
        ),
        // These name a layer already.
        (
            "@import url(\"https://x.example/a.css\") layer(y);",
            "@import url(\"https://x.example/a.css\") layer(y);",
        ),
        (
            "@import url(\"https://x.example/a.css\") LAYER(y) print;",
            "@import url(\"https://x.example/a.css\") LAYER(y) print;",
        ),
        (
            "@import url(https://x.example/a.css) /* c */ layer(y);",
            "@import url(https://x.example/a.css) /* c */ layer(y);",
        ),
    ] {
        assert_eq!(bundle(written, &[]).unwrap(), expected);
        assert_eq!(layer_unlayered_imports(written, "theme"), expected);
        let parses = sanity_parse(&format!("{expected}\n.x{{}}"));
        assert_eq!(parses, 2, "{expected}");
    }
}

/// A file that holds a remote import stays an import, in the default layer. The
/// browser then ranks all it loads there, so nothing inside it needs rewriting.
#[test]
fn a_file_holding_a_kept_import_stays_an_import_in_the_default_layer() {
    let out = bundle(
        "@import \"a.css\";\n.page{}",
        &[("a.css", "@import \"https://x.example/r.css\";\n.a{}")],
    )
    .unwrap();
    assert_eq!(out, "@import \"a.css\" layer(theme);\n.page{}");
}

#[test]
fn reports_an_import_cycle() {
    let err = bundle(
        "@import url(\"a.css\") layer(theme);",
        &[
            ("a.css", "@import url(\"parts/b.css\") layer(theme);"),
            ("parts/b.css", "@import url(\"../a.css\") layer(theme);"),
        ],
    )
    .unwrap_err();
    assert_eq!(err, ImportError::Cycle("a.css".into()));
}

#[test]
fn reports_a_missing_file() {
    let err = bundle(
        "@import url(\"style/base.css\") layer(theme);",
        &[("style/base.css", "@import \"gone.css\" layer(theme);")],
    )
    .unwrap_err();
    assert_eq!(err, ImportError::Missing("style/gone.css".into()));

    // A path that climbs out of the stylesheet root is never loaded.
    let err = bundle("@import url(\"../secret.css\") layer(theme);", &[]).unwrap_err();
    assert_eq!(err, ImportError::Missing("../secret.css".into()));
}

/// Number of top-level rules lightningcss reads from `css`, with no recovery.
fn sanity_parse(css: &str) -> usize {
    lightningcss::stylesheet::StyleSheet::parse(css, Default::default())
        .expect("bundle must parse")
        .rules
        .0
        .len()
}

/// A relative `url()` names a file next to the stylesheet that holds it. Once
/// an imported file is inlined into the entry stylesheet, its URLs must be
/// written relative to the entry's directory to still name the same file.
#[test]
fn rebases_urls_in_files_from_a_subfolder() {
    let out = bundle(
        "@import url(\"style/base.css\") layer(theme);\n@import url(\"parts/hero.css\") layer(theme);\n",
        &[
            ("style/base.css", ".a { background: url(../img/a.png); }"),
            (
                "parts/hero.css",
                ".hero { background: url(bg.jpg), url(\"./x/y.png\"); }\n\
                 @font-face { font-family: H; src: url('fonts/h.woff2') format(\"woff2\"); }\n\
                 .keep { filter: url(#goo); background: url(/root.png), url(https://cdn.example/a.png), url(data:image/png;base64,AA); }",
            ),
        ],
    )
    .unwrap();
    assert!(out.contains("url(img/a.png)"), "{out}");
    assert!(out.contains("url(parts/bg.jpg)"), "{out}");
    assert!(out.contains("url(\"parts/x/y.png\")"), "{out}");
    assert!(out.contains("src: url('parts/fonts/h.woff2')"), "{out}");
    for kept in [
        "url(#goo)",
        "url(/root.png)",
        "url(https://cdn.example/a.png)",
        "url(data:image/png;base64,AA)",
    ] {
        assert!(out.contains(kept), "{kept} in {out}");
    }

    // A file at the root keeps its URLs as written.
    let out = bundle(
        "@import \"a.css\" layer(theme);",
        &[("a.css", ".a { background: url(img/a.png); }")],
    )
    .unwrap();
    assert!(out.contains("url(img/a.png)"), "{out}");
}

/// Files that each import the next one twice expand to 2^15 copies within the
/// depth limit; the bundle stops at its size limit instead of exhausting memory.
#[test]
fn rejects_an_import_chain_that_expands_past_the_limit() {
    const CHAIN: usize = MAX_IMPORT_DEPTH - 1;
    let padding = "/* padding */".repeat(64);
    let files: Vec<(String, String)> = (0..CHAIN)
        .map(|i| {
            let next = format!("f{}.css", i + 1);
            (
                format!("f{i}.css"),
                format!(
                    "@import \"{next}\" layer(a);\n@import \"{next}\" layer(a);\n{padding}.r{i} {{ color: red; }}"
                ),
            )
        })
        .chain(std::iter::once((format!("f{CHAIN}.css"), ".end {}".to_owned())))
        .collect();
    let files: HashMap<String, String> = files.into_iter().collect();
    let start = std::time::Instant::now();
    let result = inline_local_imports("@import \"f0.css\" layer(a);", "theme", &|path| {
        files.get(path).cloned()
    });
    match result {
        Err(error) => assert_eq!(error, ImportError::TooLarge(MAX_BUNDLE_BYTES)),
        Ok(css) => panic!("bundled {} bytes instead of stopping", css.len()),
    }
    assert!(
        start.elapsed() < std::time::Duration::from_secs(5),
        "took {:?}",
        start.elapsed()
    );
}

/// Each imported file adds a stack frame here and a block around its rules,
/// which the CSS parser recurses into; a chain only a little longer than any
/// theme needs is refused before either can exhaust the stack. A stack
/// overflow cannot be caught and would take the whole server down.
#[test]
fn refuses_an_import_chain_too_deep_for_the_stack() {
    let chain = |length: usize| -> HashMap<String, String> {
        (0..length)
            .map(|i| {
                (
                    format!("f{i}.css"),
                    format!(
                        "@import \"f{}.css\" layer(a);\n.r{i} {{ color: red; }}",
                        i + 1
                    ),
                )
            })
            .chain(std::iter::once((
                format!("f{length}.css"),
                ".end {}".to_owned(),
            )))
            .collect()
    };
    let entry = "@import \"f0.css\" layer(a);";

    let files = chain(300);
    let refused =
        on_small_stack(move || inline_local_imports(entry, "a", &|path| files.get(path).cloned()));
    assert_eq!(refused, Err(ImportError::TooDeep(MAX_IMPORT_DEPTH)));

    // The deepest chain allowed bundles, and its result parses and minifies
    // without tripping the nesting limit.
    let files = chain(MAX_IMPORT_DEPTH - 1);
    let result = on_small_stack(move || {
        let css = inline_local_imports(entry, "a", &|path| files.get(path).cloned()).unwrap();
        crate::minify(&css)
    });
    assert_eq!(result.warnings, Vec::<String>::new());
    assert!(result.css.contains(".end"), "{}", result.css);
}

/// Run `work` on a thread with the 1 MiB stack a Windows main thread has, so a
/// recursion that outgrows it aborts the test run instead of passing unnoticed
/// on a larger stack.
fn on_small_stack<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(work)
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn lists_local_import_paths_relative_to_the_root() {
    let css = "@layer theme;\n@import url(\"cards.css\") layer(theme);\n\
               @import url(\"https://fonts.example/a.css\") layer(theme);\n\
               @import \"../top.css\" layer(theme);\n@import url(\"plain.css\");\n.x{}";
    assert_eq!(
        local_import_paths(css, "style/index.css"),
        ["style/cards.css", "top.css", "style/plain.css"]
    );
    assert_eq!(
        local_import_paths("@import \"../out.css\" layer(theme);", "a.css"),
        Vec::<String>::new()
    );
}

/// A browser skips `<!--` and `-->` before a top-level rule, so what follows
/// them is still an import.
#[test]
fn an_import_after_an_html_comment_marker_counts_as_an_import() {
    let css = "<!-- @import \"a.css\"; -->\n.page {}\n";
    assert_eq!(local_import_paths(css, "style.css"), ["a.css"]);
    assert_eq!(
        bundle(css, &[("a.css", ".a {}")]).unwrap(),
        "<!-- @layer theme {\n.a {}\n} -->\n.page {}\n"
    );
    assert_eq!(
        layer_unlayered_imports(css, "theme"),
        "<!-- @import \"a.css\" layer(theme); -->\n.page {}\n"
    );
    assert_eq!(
        local_import_paths(
            "<!-- @import \"a.css\"; --> <!-- @import \"b.css\";",
            "style.css"
        ),
        ["a.css", "b.css"]
    );
}

/// An imported file's rules land inside a block, where a marker would make the
/// next rule invalid.
#[test]
fn an_imported_file_loses_its_html_comment_markers() {
    assert_eq!(
        bundle(
            "@import \"a.css\" layer(x);\n",
            &[
                ("a.css", "<!-- @import \"b.css\"; .a {} -->\n"),
                ("b.css", "<!-- .b {} -->")
            ]
        )
        .unwrap(),
        "@layer x {\n  .b {}  .a {} \n\n}\n"
    );
}

/// `@import` in a prelude is no statement; a marker there is not trivia.
#[test]
fn a_marker_inside_an_import_is_not_trivia() {
    assert!(local_import_paths("@import <!-- \"a.css\";", "style.css").is_empty());
}
