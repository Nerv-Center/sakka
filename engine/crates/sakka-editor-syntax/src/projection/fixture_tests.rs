//! Keeps `tests/data/projection-fixtures.json` equal to what the parser projects.
//!
//! Web tests load these projections instead of writing them by hand. Run with
//! `SAKKA_UPDATE_PROJECTION_FIXTURES=1` to rewrite every entry's `projection`
//! from its `body`; without it, any difference fails.
use crate::EditorSource;
use crate::projection::Projection;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/data/projection-fixtures.json"
);
const UPDATE: &str = "SAKKA_UPDATE_PROJECTION_FIXTURES";

#[derive(Serialize, Deserialize)]
struct Entry<P> {
    name: String,
    body: String,
    projection: P,
}

fn project(body: &str) -> Projection {
    EditorSource::open(0, body.into()).unwrap().project()
}

#[test]
fn projection_fixtures_are_current() {
    let entries: Vec<Entry<Value>> =
        serde_json::from_str(&std::fs::read_to_string(FIXTURES).unwrap()).unwrap();
    assert!(!entries.is_empty(), "{FIXTURES} has no entries");
    if std::env::var_os(UPDATE).is_some_and(|value| value == "1") {
        let updated: Vec<Entry<Projection>> = entries
            .into_iter()
            .map(|entry| Entry {
                projection: project(&entry.body),
                name: entry.name,
                body: entry.body,
            })
            .collect();
        let mut json = serde_json::to_string_pretty(&updated).unwrap();
        json.push('\n');
        std::fs::write(FIXTURES, json).unwrap();
        return;
    }
    let stale: Vec<&str> = entries
        .iter()
        .filter(|entry| serde_json::to_value(project(&entry.body)).unwrap() != entry.projection)
        .map(|entry| entry.name.as_str())
        .collect();
    assert!(
        stale.is_empty(),
        "projection fixtures differ from the parser: {}; rerun with {UPDATE}=1 to rewrite them",
        stale.join(", ")
    );
}
