//! Project authorized private inventory metadata into the established post response.
use super::*;
use sakka_db::post_documents::ManagementPost;

impl From<ManagementPost> for PostEntry {
    fn from(row: ManagementPost) -> Self {
        match row {
            ManagementPost::Legacy {
                row,
                schedule_blocked,
                limited_editing,
            } => Self {
                limited_editing,
                ..Self::from_row(row, schedule_blocked)
            },
            ManagementPost::Managed(row) => {
                let m = row.metadata;
                let visibility = PostVisibility::from_stored(
                    row.live_visibility.as_deref().unwrap_or(&m.visibility),
                );
                Self {
                    space: row.location.space,
                    category: row.location.category,
                    status: Some(row.status),
                    limited_editing: false,
                    info: PostInfo {
                        slug: row.location.slug,
                        title: row.live_title.unwrap_or(m.title),
                        date: m.date,
                        tags: m.tags,
                        summary: (!m.summary.is_empty()).then_some(m.summary),
                        byline: (!m.byline.is_empty()).then_some(m.byline),
                        draft: m.draft,
                        content_type: row.content_type,
                        publish_at: m.publish_at,
                        visibility,
                        sticky: m.sticky,
                        parent_category: m.parent_category,
                        parent_slug: m.parent_slug,
                        license: m.license,
                        cover: m.cover,
                        modified: row
                            .modified
                            .filter(|s| *s > 0)
                            .map(|s| s.saturating_mul(1000)),
                        last_editor: None,
                    },
                }
            }
        }
    }
}
/// Apply the same private cache policy to successful and failed inventory responses.
pub(crate) async fn private_inventory_response(
    mut response: axum::response::Response,
) -> axum::response::Response {
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    response
}
