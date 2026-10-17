//! Administrative page routes; authentication is supplied by the parent router.

use crate::api::pages_handler;
use crate::serve::AppState;
use axum::{Router, routing::get};
use std::sync::Arc;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route(
            "/admin/sidebars",
            get(pages_handler::sidebars::list).post(pages_handler::sidebars::create),
        )
        .route(
            "/admin/sidebars/targets",
            get(pages_handler::sidebars::choices),
        )
        .route(
            "/admin/sidebars/{slug}/editor",
            get(pages_handler::sidebars::get).put(pages_handler::sidebars::save),
        )
        .route(
            "/admin/sidebars/{slug}/publish",
            axum::routing::post(pages_handler::sidebars::publish),
        )
        .route(
            "/admin/sidebars/{slug}/preview",
            axum::routing::post(pages_handler::sidebars::preview::preview),
        )
        .route(
            "/admin/pages",
            get(pages_handler::list).post(pages_handler::create),
        )
        .route("/admin/pages/templates", get(pages_handler::list_templates))
        .route(
            "/admin/pages/editor/catalog",
            get(pages_handler::editor::catalog::catalog),
        )
        .route(
            "/admin/publications/{id}",
            get(pages_handler::editor::publication),
        )
        .route(
            "/admin/pages/{slug}/editor",
            get(pages_handler::editor::get).put(pages_handler::editor::save),
        )
        .route(
            "/admin/pages/{slug}/publish",
            axum::routing::post(pages_handler::editor::publish),
        )
        .route(
            "/admin/pages/{slug}/preview",
            axum::routing::post(pages_handler::editor::preview),
        )
        .route(
            "/admin/pages/{slug}",
            get(pages_handler::get_one)
                .put(pages_handler::update)
                .delete(pages_handler::delete),
        )
}
