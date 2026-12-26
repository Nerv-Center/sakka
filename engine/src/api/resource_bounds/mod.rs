//! RESOURCE-BOUNDS attacks: requests through the API router that try to make
//! the server spend memory, time on its async thread, or queue slots past a
//! bound. `support` holds the budgets and how each is measured.

mod category_delete;
mod category_delete_cost;
mod css_routes;
mod download_zip;
mod hub_ended_jobs;
mod media_list;
mod preview_storage;
mod route_timeout;
mod scan;
mod sidebar_previews;
mod support;
mod svg_uploads;
mod theme_layers;
mod theme_shapes;
