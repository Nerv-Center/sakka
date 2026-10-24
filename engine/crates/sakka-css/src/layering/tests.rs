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
    let css = "@layer theme, other;\n@layer theme { .a {} }\n@layer { .b {} }\n";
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
