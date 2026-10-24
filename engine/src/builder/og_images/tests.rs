use super::*;

#[test]
fn og_theme_colors_come_from_imported_files() {
    let tmp = tempfile::TempDir::new().unwrap();
    let static_dir = tmp.path().join("mine/static");
    std::fs::create_dir_all(static_dir.join("style")).unwrap();
    std::fs::write(
        static_dir.join("style.css"),
        "@layer theme;\n@import url(\"style/base.css\") layer(theme);\n",
    )
    .unwrap();
    std::fs::write(
        static_dir.join("style/base.css"),
        ":root {\n    --bg: #010203;\n    --fg: #040506;\n    --accent: #070809;\n}\n",
    )
    .unwrap();
    let colors = theme_colors(tmp.path(), "mine");
    assert_eq!(
        (
            colors.bg.as_str(),
            colors.fg.as_str(),
            colors.accent.as_str()
        ),
        ("#010203", "#040506", "#070809")
    );
}
