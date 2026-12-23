//! Media addresses follow the storage each file is in.

use super::*;

const CDN: &str = "https://cdn.example/files";

/// Storages `local` and `cold`, an S3 storage at [`CDN`], on
/// `https://site.example`.
fn addresses() -> MediaAddresses {
    MediaAddresses {
        storages: HashMap::from([
            ("local".to_owned(), "/media".to_owned()),
            ("cold".to_owned(), CDN.to_owned()),
        ]),
        site: Some("https://site.example/media".to_owned()),
    }
}

fn library(files: &[(&str, &str, bool)]) -> HashMap<String, LibraryFacts> {
    files
        .iter()
        .map(|(name, storage, public)| {
            (
                (*name).to_owned(),
                LibraryFacts {
                    storage: Some((*storage).to_owned()),
                    public: *public,
                    ..Default::default()
                },
            )
        })
        .collect()
}

fn files() -> HashMap<String, LibraryFacts> {
    library(&[
        ("a.png", "cold", true),
        ("a.png.png", "local", true),
        ("news/a.png", "cold", true),
        ("a b.png", "cold", true),
        ("it's (1).png", "cold", true),
        ("clip.mp4", "cold", true),
        ("disk.png", "local", true),
        ("secret.png", "cold", false),
        ("gone.png", "removed", true),
    ])
}

fn corrected(html: &str) -> String {
    apply_to_html(html, &addresses(), &files())
}

#[track_caller]
fn assert_unchanged(html: &str) {
    assert_eq!(corrected(html), html);
}

#[test]
fn each_attribute_with_an_address_is_corrected() {
    for (before, after) in [
        (
            r#"<img src="/media/a.png">"#,
            r#"<img src="https://cdn.example/files/a.png">"#,
        ),
        (
            r#"<IMG SRC='/media/news/a.png' alt=''>"#,
            r#"<IMG SRC='https://cdn.example/files/news/a.png' alt=''>"#,
        ),
        (
            r#"<img src=/media/a.png>"#,
            r#"<img src=https://cdn.example/files/a.png>"#,
        ),
        (
            r#"<video poster="/media/a.png"><source src="/media/clip.mp4"></video>"#,
            r#"<video poster="https://cdn.example/files/a.png"><source src="https://cdn.example/files/clip.mp4"></video>"#,
        ),
        (
            r#"<a href="/media/a.png">a</a>"#,
            r#"<a href="https://cdn.example/files/a.png">a</a>"#,
        ),
        (
            r#"<div data-video-url="&#x2F;media&#x2F;clip.mp4">"#,
            r#"<div data-video-url="https://cdn.example/files&#x2F;clip.mp4">"#,
        ),
        (
            r#"<img src="https://cdn.example/files/disk.png">"#,
            r#"<img src="/media/disk.png">"#,
        ),
        (
            r#"<img src="https://site.example/media/a.png">"#,
            r#"<img src="https://cdn.example/files/a.png">"#,
        ),
    ] {
        assert_eq!(corrected(before), after);
    }
}

#[test]
fn srcset_entries_are_corrected_one_by_one() {
    assert_eq!(
        corrected(
            r#"<img srcset="/media/a.png 1x, /media/disk.png 2x,/media/news/a.png 3x, https://other.example/a.png 4x">"#
        ),
        r#"<img srcset="https://cdn.example/files/a.png 1x, /media/disk.png 2x,https://cdn.example/files/news/a.png 3x, https://other.example/a.png 4x">"#
    );
}

#[test]
fn css_addresses_are_corrected_in_attributes_and_style_elements() {
    for (before, after) in [
        (
            r#"<div style="background:url('/media/a.png') url(/media/disk.png)">"#,
            r#"<div style="background:url('https://cdn.example/files/a.png') url(/media/disk.png)">"#,
        ),
        (
            r#"<div style="--cover: url(&#x27;/media/a.png&#x27;)">"#,
            r#"<div style="--cover: url(&#x27;https://cdn.example/files/a.png&#x27;)">"#,
        ),
        (
            r#"<style>.a{background:URL( "/media/a.png" )}</style>"#,
            r#"<style>.a{background:URL( "https://cdn.example/files/a.png" )}</style>"#,
        ),
    ] {
        assert_eq!(corrected(before), after);
    }
    assert_unchanged(
        r#"<style>/* url(/media/a.png) */ a::after{content:"url(/media/a.png)"}</style>"#,
    );
    assert_unchanged(r#"<style>a{b:my-url(/media/a.png)}</style>"#);
}

#[test]
fn queries_and_fragments_are_kept() {
    assert_eq!(
        corrected(r#"<img src="/media/a.png?v=2&amp;w=/media/a.png#x">"#),
        r#"<img src="https://cdn.example/files/a.png?v=2&amp;w=/media/a.png#x">"#
    );
}

#[test]
fn names_match_as_a_whole() {
    assert_unchanged(r#"<img src="/media/a.png.png">"#);
    assert_unchanged(r#"<img src="/media/a.pn">"#);
    assert_unchanged(r#"<img src="/media/a.png/b">"#);
    assert_unchanged(r#"<img src="/media/a.webp">"#);
    assert_unchanged(r#"<img src="/mediathek/a.png">"#);
}

#[test]
fn encoded_names_match_their_file_and_stay_encoded() {
    for (written, name) in [
        ("/media/a%20b.png", "a%20b.png"),
        ("/media/it%27s%20%281%29.png", "it%27s%20%281%29.png"),
        ("/media/it&#39;s (1).png", "it&#39;s (1).png"),
        ("/media/news%2Fa.png", "news%2Fa.png"),
    ] {
        assert_eq!(
            corrected(&format!(r#"<img src="{written}">"#)),
            format!(r#"<img src="{CDN}/{name}">"#)
        );
    }
    assert_unchanged(r#"<img src="/media/%ff.png">"#);
}

#[test]
fn a_name_that_looks_encoded_does_not_open_a_private_file() {
    let files = library(&[("a%20b.png", "cold", true), ("a b.png", "cold", false)]);
    let html = r#"<img src="/media/a%20b.png">"#;
    assert_eq!(apply_to_html(html, &addresses(), &files), html);
}

#[test]
fn a_private_file_never_gets_the_public_address() {
    assert_unchanged(r#"<img src="/media/secret.png">"#);
    assert_eq!(
        corrected(r#"<img src="https://cdn.example/files/secret.png">"#),
        r#"<img src="/media/secret.png">"#
    );
    assert_eq!(
        corrected(r#"<img src="https://cdn.example/files/.variants/secret.png.webp">"#),
        r#"<img src="/media/.variants/secret.png.webp">"#
    );
}

#[test]
fn variants_follow_their_original() {
    let files = library(&[("news/clip.mp4", "cold", true)]);
    assert_eq!(
        apply_to_html(
            r#"<source src="/media/news/.variants/clip.mp4.av1.mp4">"#,
            &addresses(),
            &files
        ),
        r#"<source src="https://cdn.example/files/news/.variants/clip.mp4.av1.mp4">"#
    );
}

#[test]
fn unknown_files_storages_and_sites_are_unchanged() {
    for html in [
        r#"<img src="/media/missing.png">"#,
        r#"<img src="https://cdn.example/files/missing.png">"#,
        r#"<img src="/media/gone.png">"#,
        r#"<img src="https://other.example/media/a.png">"#,
        r#"<img src="//cdn.example/files/disk.png">"#,
    ] {
        assert_unchanged(html);
    }
}

#[test]
fn text_that_looks_like_an_address_is_unchanged() {
    for html in [
        r#"<p>src="/media/a.png" and url(/media/a.png)</p>"#,
        r#"<img alt="/media/a.png" title="/media/a.png">"#,
        r#"<!-- <img src="/media/a.png"> -->"#,
        r#"<script>const image = '<img src="/media/a.png">';</script>"#,
        r#"<textarea><img src="/media/a.png"></textarea>"#,
        r#"<p>1 < 2</p><img src="/media/a.png""#,
    ] {
        assert_unchanged(html);
    }
}

#[test]
fn a_storage_address_is_escaped_for_the_attribute() {
    let mut addresses = addresses();
    addresses
        .storages
        .insert("cold".into(), r#"https://cdn.example/a&b"'(c)"#.into());
    for (before, after) in [
        (
            r#"<img src="/media/a.png">"#,
            r#"<img src="https://cdn.example/a&amp;b%22%27%28c%29/a.png">"#,
        ),
        (
            r#"<div style="background:url(/media/a.png)">"#,
            r#"<div style="background:url(https://cdn.example/a&amp;b%22%27%28c%29/a.png)">"#,
        ),
    ] {
        assert_eq!(apply_to_html(before, &addresses, &files()), after);
    }
}

#[test]
fn an_address_and_a_focal_point_change_together() {
    let mut files = files();
    files.get_mut("a.png").unwrap().focal = Some((2500, 7500));
    assert_eq!(
        apply_to_html(
            r#"<img src=/media/a.png style=background:url(/media/news/a.png)>"#,
            &addresses(),
            &files
        ),
        r#"<img src=https://cdn.example/files/a.png style="--focal:25% 75%;background:url(https://cdn.example/files/news/a.png)">"#
    );
}

#[test]
fn an_address_that_is_right_for_one_of_two_storages_is_kept() {
    let mut addresses = addresses();
    addresses
        .storages
        .insert("news".into(), format!("{CDN}/news"));
    let files = library(&[("a.png", "local", true), ("news/a.png", "cold", true)]);
    let html = r#"<img src="https://cdn.example/files/news/a.png">"#;
    assert_eq!(apply_to_html(html, &addresses, &files), html);
}

#[test]
fn a_private_file_wins_when_storages_overlap() {
    let mut addresses = addresses();
    addresses
        .storages
        .insert("news".into(), format!("{CDN}/news"));
    let files = library(&[("a.png", "news", false), ("news/a.png", "cold", true)]);
    assert_eq!(
        apply_to_html(
            r#"<img src="https://cdn.example/files/news/a.png">"#,
            &addresses,
            &files
        ),
        r#"<img src="/media/a.png">"#
    );
}

#[test]
fn alt_text_and_address_come_from_the_same_file() {
    let mut files = files();
    files.get_mut("a b.png").unwrap().alt_text = Some("A cat".into());
    for src in ["/media/a%20b.png", "https://site.example/media/a%20b.png"] {
        assert_eq!(
            apply_to_html(
                &format!(r#"<img src="{src}" alt="{LIBRARY_ALT}">"#),
                &addresses(),
                &files
            ),
            r#"<img src="https://cdn.example/files/a%20b.png" alt="A cat">"#
        );
    }
}

#[test]
fn media_names_lists_every_name_a_page_refers_to() {
    let html = r#"<img src="/media/a%20b.png?v=1"><a href="https://cdn.example/files/x.pdf">x</a><img src="/media/a%20b.png"><p>/media/no.png</p>"#;
    let mut names = media_names(html, &addresses(), 2).unwrap();
    names.sort();
    assert_eq!(names, ["a b.png", "x.pdf"]);
    assert_eq!(media_names(html, &addresses(), 1), None);
}

#[test]
fn short_comments_end_where_a_browser_ends_them() {
    let image = r#"<img src="/media/a.png">"#;
    let after = r#"<img src="https://cdn.example/files/a.png">"#;
    for comment in ["<!-->", "<!--->", "<!--x--!>", "<!---->", "<!--x--->"] {
        assert_eq!(
            corrected(&format!("{comment}{image}-->")),
            format!("{comment}{after}-->")
        );
    }
}

#[test]
fn elements_that_hold_text_are_unchanged() {
    let image = r#"<img src="/media/a.png">"#;
    for name in ["title", "textarea", "iframe", "noscript", "xmp"] {
        assert_unchanged(&format!("<{name}>{image}</{name}>"));
    }
    assert_unchanged(&format!("<svg><![CDATA[{image}]]></svg>"));
}

#[test]
fn only_images_are_read_without_a_remote_storage() {
    let addresses = MediaAddresses {
        storages: HashMap::from([("local".to_owned(), "/media".to_owned())]),
        site: Some("https://site.example/media".to_owned()),
    };
    let html = r#"<a href="/media/x.pdf"><img src="/media/a.png" srcset="/media/b.png"></a><style>a{b:url(/media/c.png)}</style>"#;
    assert_eq!(media_names(html, &addresses, 10).unwrap(), ["a.png"]);
}

/// The attribute names compared and the files looked up for `html`.
fn work(html: &str) -> usize {
    markup::COMPARISONS.set(0);
    let mut lookups = 0;
    rewrite_html(html, &addresses(), &mut |_| {
        lookups += 1;
        None
    });
    lookups + markup::COMPARISONS.get()
}

#[test]
fn the_work_grows_in_line_with_the_page() {
    let one_tag = |count| format!("<img {}>", "src=/media/a.png content alt ".repeat(count));
    let one_meta = |count| format!("<meta {}>", "content=/media/a.png ".repeat(count));
    let many_tags = |count| r#"<img src="/media/a.png" style="a:b">"#.repeat(count);
    let srcset = |count| format!(r#"<img srcset="{}">"#, "/media/a.png 1x, ".repeat(count));
    let pages: [&dyn Fn(usize) -> String; 4] = [&one_tag, &one_meta, &many_tags, &srcset];
    for page in pages {
        let (small, large) = (work(&page(200)), work(&page(2000)));
        assert!(small >= 200, "{small}");
        assert!(large <= small * 11, "{small} steps grew to {large}");
    }
}

#[test]
fn prefixes_come_from_the_configuration() {
    let config: crate::config::MediaConfig = toml::from_str(
        "[backends.local]\ntype = 'local'\n\
         [backends.cold]\ntype = 's3'\npublic_url = 'https://cdn.example/files/'\n",
    )
    .unwrap();
    let addresses = MediaAddresses::new("https://site.example/", &config);
    assert_eq!(addresses.storage_prefixes(), [CDN, "/media"]);
    assert_eq!(
        apply_to_html(r#"<img src="/media/a.png">"#, &addresses, &files()),
        r#"<img src="https://cdn.example/files/a.png">"#
    );
}
