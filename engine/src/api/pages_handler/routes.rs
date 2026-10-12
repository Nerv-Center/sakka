//! Administrative page routes; authentication is supplied by the parent router.

use std::sync::Arc;
use axum::{Router, routing::get};
use crate::serve::AppState;
use crate::api::pages_handler;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/admin/pages",                  get(pages_handler::list).post(pages_handler::create))
        .route("/admin/pages/templates",        get(pages_handler::list_templates))
        .route("/admin/pages/{slug}",
            get(pages_handler::get_one)
            .put(pages_handler::update)
            .delete(pages_handler::delete))
}
