//! Tag labels must publish without becoming unsafe output paths.

use super::*;

const QUOTED_SEGMENT: &str =
    "~tag-4b6d5fd2e752c4a44f86a98aeea1f6e04d17073ab36e7688b1e27130112a8568";

#[test]
fn quoted_tags_publish_an_atomic_generation() {
    let tmp = TempDir::new().unwrap();
    fs::write(
        tmp.path().join("sakka.toml"),
        "title='Tags'\nbase_url='https://example.test'\nposts_per_page=1\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let tags = [
        "rust",
        "quote\"tag",
        "日本語",
        "hello world",
        "a&b",
        "../escape",
        "a/b",
        "a\\b",
        "CON",
        "<script>alert(1)</script>",
        QUOTED_SEGMENT,
    ];
    let spaces = [("blog", "blogs"), ("wiki", "wikis"), ("notes", "notes")];
    for (kind, _) in spaces {
        let category = tmp.path().join(format!("content/{kind}/news"));
        fs::create_dir_all(&category).unwrap();
        fs::write(
            category.parent().unwrap().join("_space.toml"),
            format!("name='{kind}'\nspace_type='{kind}'\n"),
        )
        .unwrap();
        for number in 1..=2 {
            fs::write(
                category.join(format!("post-{number}.typ")),
                format!(
                    "---\ntitle='Post {number}'\ndate='2026-01-01'\ntags={}\n---\n= Post {number}\n",
                    serde_json::to_string(&tags).unwrap()
                ),
            )
            .unwrap();
        }
    }
    let output = tmp.path().join("public");
    crate::builder::build(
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
    )
    .expect("quoted tag labels must not prevent publication");
    let snapshot = crate::publication::Snapshot::open(&output).unwrap();
    let root = snapshot.path();
    let sitemap = fs::read_to_string(root.join("sitemap.xml")).unwrap();
    for (kind, prefix) in spaces {
        let base = format!("{prefix}/{kind}");
        let article =
            fs::read_to_string(root.join(format!("{base}/news/post-1/index.html"))).unwrap();
        let listing = fs::read_to_string(root.join(if kind == "notes" {
            format!("{base}/index.html")
        } else {
            format!("{base}/news/index.html")
        }))
        .unwrap();
        for tag in tags {
            let path = sakka_content::navigation::tags::path_segment(tag);
            let segment = sakka_content::navigation::tags::url_segment(tag);
            if tag == "quote\"tag" {
                assert_eq!(path, QUOTED_SEGMENT);
            }
            if tag == "rust" || tag == "日本語" {
                assert_eq!(path, tag, "existing working directories must not move");
            }
            let url = format!("https://example.test/{base}/tags/{segment}/");
            let archive =
                fs::read_to_string(root.join(format!("{base}/tags/{path}/index.html"))).unwrap();
            let next =
                fs::read_to_string(root.join(format!("{base}/tags/{path}/page/2/index.html")))
                    .unwrap();
            for (name, html) in [("article", &article), ("listing", &listing)] {
                assert!(
                    html.contains(&format!("href=\"{url}\"")),
                    "{kind} {name}: {tag:?}"
                );
            }
            assert!(archive.contains(&format!("rel=\"canonical\" href=\"{url}\"")));
            assert!(archive.contains(&format!("property=\"og:url\" content=\"{url}\"")));
            assert!(
                archive.contains(&format!("href=\"{url}page/2/\"")),
                "next link: {tag:?}"
            );
            assert!(
                next.contains(&format!("href=\"{url}\"")),
                "previous link: {tag:?}"
            );
            assert!(sitemap.contains(&format!("<loc>{url}</loc>")));
            assert!(!archive.contains("<script>alert(1)</script>"));
            if tag == "quote\"tag" {
                assert!(archive.contains("<h1>#quote&quot;tag</h1>"));
            }
        }
        assert_eq!(
            fs::read_dir(root.join(format!("{base}/tags")))
                .unwrap()
                .count(),
            tags.len()
        );
        assert!(!root.join(format!("{base}/escape")).exists());
    }
}
