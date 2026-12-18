//! Fixtures for protected content routes: table sources, post documents,
//! spaces, categories, legacy posts, media, scoped settings and themes.
//!
//! Each fixture sends one concrete request as the account that holds the
//! route's authority. Objects the request needs (a post document, a table
//! source, an uploaded file, a theme directory) are created by its setup
//! step through the real router or the project directory before the run.

mod content;
mod post_documents;
mod settings_themes;
mod support;
mod table_sources;

use super::fixtures::Fixture;

pub(super) fn all() -> Vec<Fixture> {
    let mut fixtures = table_sources::all();
    fixtures.extend(post_documents::all());
    fixtures.extend(content::all());
    fixtures.extend(settings_themes::all());
    fixtures
}

pub(super) fn no_write_all() -> Vec<Fixture> {
    let mut fixtures = post_documents::no_write_all();
    fixtures.extend(content::no_write_all());
    fixtures
}
