//! The site build rewrites `<video src>` elements of encoded videos into
//! `<source>` children by searching the compiled post HTML for the text
//! `<video`. A writer can place that text inside an attribute value of another
//! element. The sanitizer writes `<` as `&lt;` there. With a raw `<` the rewrite
//! would take the attribute for a video and replace everything up to the next
//! `</video>`, dropping the writer's own markup in between.
//!
//! The test builds a post whose body holds an image titled `<video` with an
//! encoded video as its `src`, a paragraph, then a real video, and asserts
//! that the paragraph is still on the built page.

use super::support::built_post;
use std::collections::HashMap;

const BODY: &str = "#html.elem(\"img\", attrs: (title: \"<video\", src: \"/media/a.mp4\"))\n\nkeep\n\n#html.elem(\"video\", attrs: (src: \"/media/b.mp4\"))\n";

#[test]
fn a_video_named_inside_an_attribute_does_not_drop_the_markup_after_it() {
    // Both files have a finished H.264 encode and no AV1 variant.
    let encoded = HashMap::from([("a.mp4".to_owned(), false), ("b.mp4".to_owned(), false)]);
    let page = built_post(BODY, &encoded);
    assert!(
        page.contains("/media/b.mp4") || page.contains("<source"),
        "the real video is on the page: {page}"
    );
    assert!(
        page.contains("keep</p>"),
        "the paragraph was dropped: {page}"
    );
}
