//! Values that accounts below operator set, checked where they reach output
//! another reader gets: navigation link URLs, post covers saved through the
//! post-document routes, post titles in the RSS feed, inline styles in post
//! bodies and post bodies after the video variant rewrite. A template scan
//! lists every value the themes and the renderer place in a URL, a CSS or a
//! raw-HTML position with what guards it.
//!
//! Each test asserts the safe outcome: the write is refused, or the output
//! keeps the value inside its element, attribute, URL or XML text. A failing
//! test marks a value that changes the structure of another reader's page.

mod feed_titles;
mod nav_links;
mod post_document_covers;
mod post_styles;
mod support;
mod template_scan;
mod video_rewrite;
