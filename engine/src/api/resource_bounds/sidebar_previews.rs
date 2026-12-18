//! Every editor preview checks the CSS of each published shared sidebar
//! again. A space admin's portal preview, with sidebars that each hold the
//! most costly page CSS the parser accepts, must leave the server answering.

use super::support::{
    DEFAULT_THEME, Instance, PUBLIC_SPACE, costly_sheet, json_request, probe_while,
};
use serde_json::json;

/// How many published sidebars hold the costly sheet. Up to 64 are allowed;
/// four already take seconds in a debug build.
const SIDEBARS: usize = 4;
/// The page CSS limit, `PageDocument::validate`.
const PAGE_CSS: usize = 64 * 1024;

/// Publish [`SIDEBARS`] sidebars whose page CSS is [`costly_sheet`].
async fn publish_costly_sidebars(instance: &Instance) {
    let draft: sakka_content::sidebar_document::SidebarDraft = serde_json::from_value(json!({
        "title": "Costly sidebar",
        "document": {"theme": DEFAULT_THEME, "css": costly_sheet(PAGE_CSS)},
    }))
    .expect("sidebar draft");
    // The first is checked as the editor's save checks it; the others are
    // copies of the row, which skips checking the same sheet again.
    sakka_db::sidebars::create(&instance.state.pool, "rb-sidebar-0", &draft)
        .await
        .expect("the costly sheet is accepted");
    for index in 1..SIDEBARS {
        sqlx::query(
            "INSERT INTO sidebars (slug, draft_json) \
             SELECT $1, draft_json FROM sidebars WHERE slug = 'rb-sidebar-0'",
        )
        .bind(format!("rb-sidebar-{index}"))
        .execute(&instance.state.pool)
        .await
        .expect("copy sidebar");
    }
    sqlx::query("UPDATE sidebars SET published_json = draft_json")
        .execute(&instance.state.pool)
        .await
        .expect("publish sidebars");
}

#[tokio::test]
async fn a_portal_preview_with_costly_sidebars_leaves_the_server_answering() {
    let instance = Instance::build().await;
    instance.install_default_theme();
    publish_costly_sidebars(&instance).await;
    let probed = probe_while(
        &instance.app,
        json_request(
            &instance.space_admin,
            "POST",
            &format!("/spaces/{PUBLIC_SPACE}/portal/preview"),
            &json!({"draft": {"document": {}}}),
        ),
    )
    .await;
    eprintln!(
        "portal preview with {SIDEBARS} costly sidebars: status {}, took {:?}, \
         probe answered {:?} late, {}",
        probed.answer.status, probed.took, probed.probe_late, probed.answer.start
    );
    let mut failures = Vec::new();
    if !probed.answer.status.is_success() {
        failures.push(format!("preview answered {}", probed.answer.status));
    }
    if probed.stalled() {
        failures.push(format!("held the thread {:?}", probed.thread_held));
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
