use super::*;
use crate::media_read::{LoadMediaRows, LoadedRows};
use sakka_content::render::library_media::LibraryFacts;
use std::collections::HashMap;

struct FakeRows {
    library: HashMap<String, LibraryFacts>,
}

impl LoadMediaRows for FakeRows {
    fn load(&self, _names: &[String], _spaces: &[String]) -> anyhow::Result<LoadedRows> {
        Ok(LoadedRows::default())
    }

    fn library(&self) -> anyhow::Result<HashMap<String, LibraryFacts>> {
        Ok(self.library.clone())
    }
}

#[test]
fn built_page_gets_library_alt_and_focal() {
    let tmp = TempDir::new().unwrap();
    fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"https://example.com\"\n",
    )
    .unwrap();
    let category = tmp.path().join("content/news/general");
    fs::create_dir_all(&category).unwrap();
    fs::write(
        category.parent().unwrap().join("_space.toml"),
        "name='News'\n",
    )
    .unwrap();
    fs::write(
        category.join("post.typ"),
        "---\ntitle = \"Post\"\ndate = \"2026-01-01\"\n---\n#import \"sakka.typ\": media\n#media(\"a.png\")",
    )
    .unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();

    let output = tmp.path().join("output");
    let rows = FakeRows {
        library: HashMap::from([(
            "a.png".to_owned(),
            LibraryFacts {
                alt_text: Some("A cat".to_owned()),
                focal: Some((2500, 7500)),
                ..Default::default()
            },
        )]),
    };
    build(
        tmp.path(),
        &output,
        false,
        &Default::default(),
        "",
        &Default::default(),
        &[],
        None,
        false,
        None,
        &Default::default(),
        &rows,
        Default::default(),
    )
    .unwrap();

    let html = fs::read_to_string(output.join("blogs/news/general/post/index.html")).unwrap();
    assert!(html.contains(r#"alt="A cat""#), "{html}");
    assert!(html.contains("--focal:25% 75%;"), "{html}");
}
