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
    inline_local_imports(css, &|path| files.get(path).cloned())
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
                  @import url(\"plain.css\");\n\
                  @import url(\"print.css\") layer(theme) print;\n\
                  body { color: red; }";
    let out = bundle(
        remote,
        &[
            ("plain.css", "never { read: 1 }"),
            ("print.css", "never { read: 2 }"),
        ],
    )
    .unwrap();
    assert_eq!(
        out, remote,
        "remote, rooted, unlayered and media imports stay"
    );

    // A local import before a kept one stays an import too: inlining it would
    // put a block before an @import, which browsers then ignore.
    let mixed = "@import url(\"local.css\") layer(theme);\n\
                 @import url(\"https://fonts.example/inter.css\");\n\
                 @import url(\"late.css\") layer(theme);\n";
    let out = bundle(mixed, &[("local.css", ".local{}"), ("late.css", ".late{}")]).unwrap();
    assert_eq!(
        out,
        "@import url(\"local.css\") layer(theme);\n\
         @import url(\"https://fonts.example/inter.css\");\n\
         @layer theme {\n.late{}\n}\n"
    );

    // Imports after the first rule are not imports at all; leave them.
    let late = "body{}\n@import url(\"x.css\") layer(theme);";
    assert_eq!(bundle(late, &[("x.css", ".x{}")]).unwrap(), late);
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
