use anyhow::{anyhow, Result};
use typst_as_lib::TypstEngine;

/// Sakka's built-in Typst helper library, injected as a virtual file.
/// Authors use it via: #import "sakka.typ": youtube, web-img, accordion, sort-table
const SAKKA_HELPERS: &str = include_str!("sakka_helpers.typ");

pub fn compile_typst(typst_body: &str) -> Result<String> {
    let engine = TypstEngine::builder()
        .main_file(typst_body)
        .with_static_source_file_resolver([("sakka.typ", SAKKA_HELPERS)])
        .build();

    let result = engine.compile();

    if !result.warnings.is_empty() {
        for w in &result.warnings {
            eprintln!("  typst warning: {w:?}");
        }
    }

    let doc = result
        .output
        .map_err(|e| anyhow!("Typst compilation failed: {e:?}"))?;

    let html = typst_html::html(&doc)
        .map_err(|errs| {
            let msgs: Vec<String> = errs.iter().map(|e| format!("{e:?}")).collect();
            anyhow!("HTML generation failed:\n{}", msgs.join("\n"))
        })?;

    Ok(extract_body(&html))
}

/// Extract the content between <body> and </body> tags.
/// Falls back to the full string if no body tags are found.
fn extract_body(html: &str) -> String {
    let start = html.find("<body>");
    let end = html.rfind("</body>");

    match (start, end) {
        (Some(s), Some(e)) => html[s + 6..e].trim().to_string(),
        _ => html.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_basic_compilation() {
        let html = compile_typst("= Hello\nSome text").unwrap();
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
        let html = compile_typst(source).unwrap();
        assert!(html.contains("youtube.com/embed/dQw4w9WgXcQ"), "youtube iframe missing");
        assert!(html.contains("example.com/img.jpg"), "web-img missing");
        assert!(html.contains("<details"), "accordion missing");
        assert!(html.contains("<summary"), "accordion summary missing");
        assert!(html.contains("class=\"sortable\""), "sortable table class missing");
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
        let html = compile_typst(source).unwrap();
        assert!(html.contains("<tfoot"), "tfoot missing");
    }

    #[test]
    fn test_youtube_url_extraction() {
        let source = r#"
#import "sakka.typ": youtube
#youtube("https://www.youtube.com/watch?v=dQw4w9WgXcQ")
"#;
        let html = compile_typst(source).unwrap();
        assert!(html.contains("youtube.com/embed/dQw4w9WgXcQ"), "ID not extracted from full URL");
    }

    #[test]
    fn test_web_img_with_caption() {
        let source = r#"
#import "sakka.typ": web-img
#web-img("https://example.com/photo.jpg", alt: "A photo", caption: [Photo credit])
"#;
        let html = compile_typst(source).unwrap();
        assert!(html.contains("<figure"), "figure wrapper missing");
        assert!(html.contains("<figcaption"), "figcaption missing");
        assert!(html.contains("Photo credit"), "caption text missing");
    }
}
