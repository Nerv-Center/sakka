//! Fixtures for the article and HTML preview routes.

use super::fixtures::{Fixture, body, fixture, writes_nothing};
use super::world::Actor;
use axum::http::Method;
use serde_json::json;

fn html_preview() -> Fixture {
    fixture(Method::POST, "/preview/html", Actor::Writer, None, |_| {
        body("/preview/html", json!({"html": "<p>Synthetic preview</p>"}))
    })
}

/// Compile an unsaved article body, as a writer in one space.
fn article_preview() -> Fixture {
    fixture(Method::POST, "/preview", Actor::Writer, None, |_| {
        body(
            "/preview",
            json!({"body": "= Synthetic preview

Body text."}),
        )
    })
}

pub(super) fn all() -> Vec<Fixture> {
    Vec::new()
}

pub(super) fn no_write_all() -> Vec<Fixture> {
    vec![html_preview(), article_preview()]
}

writes_nothing! {
    html_preview_makes_no_lasting_write => html_preview,
    article_preview_makes_no_lasting_write => article_preview,
}
