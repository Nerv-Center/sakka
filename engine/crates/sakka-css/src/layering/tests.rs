use super::*;

#[test]
fn wraps_rules_appended_after_the_layered_rules() {
    let css = "@layer theme;\n@import url(\"a.css\") layer(theme);\n@layer theme { .a {} }\n:root { --radius: 4px; }\n";
    assert_eq!(
        wrap_loose_rules(css, "theme"),
        "@layer theme;\n@import url(\"a.css\") layer(theme);\n@layer theme { .a {} }\n@layer theme {\n:root { --radius: 4px; }\n}\n",
    );
}

#[test]
fn wraps_each_run_between_layer_blocks() {
    let css = ".a {}\n.b {}\n@layer x { .c {} }\n@media (width > 1px) { .d {} }\n";
    assert_eq!(
        wrap_loose_rules(css, "theme"),
        "@layer theme {\n.a {}\n.b {}\n}\n@layer x { .c {} }\n@layer theme {\n@media (width > 1px) { .d {} }\n}\n",
    );
}

#[test]
fn a_sheet_with_every_rule_layered_is_unchanged() {
    let css = "@layer theme, other;\n@layer theme { .a {} }\n@layer other { .b {} }\n";
    assert_eq!(wrap_loose_rules(css, "theme"), css);
}

#[test]
fn charset_import_and_namespace_stay_in_front() {
    let css = "@charset \"utf-8\";\n@import url(\"x.css\");\n@namespace svg url(http://www.w3.org/2000/svg);\n.a {}\n";
    assert_eq!(
        wrap_loose_rules(css, "theme"),
        "@charset \"utf-8\";\n@import url(\"x.css\");\n@namespace svg url(http://www.w3.org/2000/svg);\n@layer theme {\n.a {}\n}\n",
    );
}

#[test]
fn import_urls_and_anonymous_layers_do_not_confuse_the_scan() {
    // A url that looks like layer(, and an anonymous layer after a tab.
    let css = "@import url(\"player(1).css\");\n@import url(\"b.css\")\tlayer;\n.a {}\n";
    assert_eq!(
        wrap_loose_rules(css, "theme"),
        "@import url(\"player(1).css\");\n@import url(\"b.css\")\tlayer;\n@layer theme {\n.a {}\n}\n",
    );
}

#[test]
fn braces_and_semicolons_in_comments_and_strings_do_not_split_rules() {
    let css = ".a { content: \"}\"; } /* { ; */ .b { content: '{'; }\n";
    assert_eq!(
        wrap_loose_rules(css, "theme"),
        "@layer theme {\n.a { content: \"}\"; } /* { ; */ .b { content: '{'; }\n}\n",
    );
}

#[test]
fn an_unterminated_string_ends_at_the_newline_and_the_scan_goes_on() {
    let css = ".a { content: \"x\n}\n@layer theme { .b {} }\n.c {}\n";
    assert_eq!(
        wrap_loose_rules(css, "theme"),
        "@layer theme {\n.a { content: \"x\n}\n}\n@layer theme { .b {} }\n@layer theme {\n.c {}\n}\n",
    );
}

#[test]
fn a_layer_word_in_a_comment_or_string_is_not_a_layer() {
    let css = "/* @layer theme { */\n.a::before { content: \"@layer\"; }\n";
    assert_eq!(
        wrap_loose_rules(css, "theme"),
        "/* @layer theme { */\n@layer theme {\n.a::before { content: \"@layer\"; }\n}\n",
    );
}

#[test]
fn the_result_parses_cleanly() {
    let css = "@layer theme;\n@import url(\"a.css\") layer(theme);\n@layer theme { .a { color: red; } }\n:root { --radius: 4px; }\n@font-face { font-family: X; src: url(x.woff2); }\n";
    let result = crate::minify(&wrap_loose_rules(css, "theme"));
    assert!(result.warnings.is_empty(), "{:?}", result.warnings);
}

/// No order statement can name an anonymous layer, so left at the top level it
/// would outrank the tokens and settings.
#[test]
fn an_anonymous_layer_block_goes_into_the_theme_layer() {
    assert_eq!(
        wrap_loose_rules("@layer { :root { --accent: #222 } }\n", "theme"),
        "@layer theme {\n@layer { :root { --accent: #222 } }\n}\n"
    );
    assert_eq!(
        wrap_loose_rules(".a {}\n@layer { .b {} }\n.c {}\n", "theme"),
        "@layer theme {\n.a {}\n@layer { .b {} }\n.c {}\n}\n"
    );
    assert_eq!(
        wrap_loose_rules("@layer /* no name */ { .b {} }\n", "theme"),
        "@layer theme {\n@layer /* no name */ { .b {} }\n}\n"
    );
}

/// The engine's statement first, with a layer of the child after it.
#[test]
fn a_layer_named_after_the_engine_order_stays_below_the_engine_layers() {
    let engine = LAYER_ORDER.join(", ");
    let css = format!("@layer {engine};\n@layer mine {{ .a {{}} }}\n");
    assert_eq!(
        declare_layer_order(&css),
        format!("@layer theme, mine, sakka-tokens, sakka-settings, sakka-reader;\n{css}")
    );
    let unchanged = format!("@layer {engine};\n@layer theme.base {{ .a {{}} }}\n");
    assert_eq!(declare_layer_order(&unchanged), unchanged);
}

#[test]
fn a_layer_named_by_an_import_with_a_comment_is_listed() {
    let css = "@import url(\"p.css\") /* c */ layer(mine);\n";
    assert_eq!(
        declare_layer_order(css),
        format!("@layer mine, theme, sakka-tokens, sakka-settings, sakka-reader;\n{css}")
    );
}

/// Layers rank in the order first named, so a name a comment hides from the list
/// would rank below the names after it.
#[test]
fn a_comment_in_a_layer_statement_keeps_the_names_in_order() {
    for statement in [
        "@layer a /* x */, b;",
        "@layer /* x */ a, /* y */ b /* z */;",
        "@layer a /* x, y */, b;",
        "@layer a /* { */, b;",
    ] {
        let css = format!("{statement}\n@layer b {{ .b {{}} }}\n@layer a {{ .a {{}} }}\n");
        assert_eq!(
            declare_layer_order(&css),
            format!("@layer a, b, theme, sakka-tokens, sakka-settings, sakka-reader;\n{css}"),
            "{statement}"
        );
        assert_eq!(wrap_loose_rules(&css, "theme"), css, "{statement}");
    }
}

/// `a b` is not a layer list a browser accepts, and a comment must not make it one.
#[test]
fn a_part_of_a_layer_statement_that_is_no_name_is_not_listed() {
    let css = "@layer a b, /* x */ c d /* y */, e;\n";
    assert_eq!(
        declare_layer_order(css),
        format!("@layer e, theme, sakka-tokens, sakka-settings, sakka-reader;\n{css}")
    );
}

/// A browser skips `<!--` and `-->` between top-level rules, but inside a block
/// they make the next rule invalid.
#[test]
fn html_comment_markers_stay_outside_the_wrapper() {
    assert_eq!(
        wrap_loose_rules("<!-- .a { color: red } -->\n", "theme"),
        "<!-- @layer theme {\n.a { color: red }\n} -->\n"
    );
    assert_eq!(
        wrap_loose_rules(".a {}\n<!--\n.b {}\n--> .c {}\n", "theme"),
        "@layer theme {\n.a {}\n}\n<!--\n@layer theme {\n.b {}\n}\n--> @layer theme {\n.c {}\n}\n"
    );
    assert_eq!(
        wrap_loose_rules("<!----> /* c */ <!-- .a {}", "theme"),
        "<!----> /* c */ <!-- @layer theme {\n.a {}\n}"
    );
}

/// There a marker is part of the rule, and a browser drops that rule with it.
#[test]
fn a_marker_inside_a_rule_is_left_in_the_rule() {
    for css in [
        ".a <!-- .b { color: red }\n",
        ".a { color: red; <!-- color: blue; }\n",
        ".a --> { color: red }\n",
    ] {
        assert_eq!(
            wrap_loose_rules(css, "theme"),
            format!("@layer theme {{\n{}\n}}\n", css.trim_end()),
        );
    }
}

/// In a comment or a string, `<!--` is not a marker.
#[test]
fn a_marker_in_a_comment_or_string_is_not_a_marker() {
    let css = "/* <!-- */ .a { content: \"-->\"; } /* --> */ .b {}\n";
    assert_eq!(
        wrap_loose_rules(css, "theme"),
        "/* <!-- */ @layer theme {\n.a { content: \"-->\"; } /* --> */ .b {}\n}\n"
    );
}

#[test]
fn a_layer_statement_after_a_marker_still_names_its_layers() {
    let css = "<!-- @layer a, b; -->\n.c {}\n";
    assert_eq!(
        declare_layer_order(css),
        format!("@layer a, b, theme, sakka-tokens, sakka-settings, sakka-reader;\n{css}")
    );
}

#[test]
fn the_markers_at_the_start_of_top_level_statements_can_be_removed() {
    assert_eq!(
        without_html_markers("<!-- .a { b: \"<!--\"; } --> /* --> */ .c <!-- {}"),
        " .a { b: \"<!--\"; }  /* --> */ .c <!-- {}"
    );
    assert_eq!(without_html_markers(".a {}\n"), ".a {}\n");
}

#[test]
fn a_rule_after_a_marker_survives_the_minifier_once_wrapped() {
    let wrapped = wrap_loose_rules("<!-- .a { color: red } -->", "theme");
    let result = crate::minify(&wrapped);
    assert!(result.warnings.is_empty(), "{:?}", result.warnings);
    assert!(result.css.contains(".a{color:red}"), "{}", result.css);
}

/// A layer named before the engine's statement, or with no such statement, ranks
/// below `theme`.
#[test]
fn a_layer_named_first_stays_below_the_theme() {
    let statement = format!("@layer {};\n", LAYER_ORDER.join(", "));
    for css in [
        "@layer mine { .a {} }\n".to_owned(),
        format!("@layer mine {{ .a {{}} }}\n{statement}"),
    ] {
        assert_eq!(
            declare_layer_order(&css),
            format!("@layer mine, theme, sakka-tokens, sakka-settings, sakka-reader;\n{css}")
        );
    }
}
