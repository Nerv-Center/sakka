//! Fixtures for the HTML preview route.

use super::fixtures::{Fixture, body, fixture, writes_nothing};
use super::world::Actor;
use axum::http::Method;
use serde_json::json;

fn html_preview() -> Fixture {
    fixture(Method::POST, "/preview/html", Actor::Writer, None, |_| {
        body("/preview/html", json!({"html": "<p>Synthetic preview</p>"}))
    })
}

pub(super) fn all() -> Vec<Fixture> {
    Vec::new()
}

pub(super) fn no_write_all() -> Vec<Fixture> {
    vec![html_preview()]
}

writes_nothing! {
    html_preview_makes_no_lasting_write => html_preview,
}
