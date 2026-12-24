//! Post API payloads and frontmatter projections. List projections use indexed metadata.
use crate::api::posts::*;
use sakka_content::content::post_visibility::PostVisibility;

/// Public-facing contributor projection used by `PostInfo.last_editor`
/// and the contributors endpoint.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct Contributor {
    pub identity: String,
    pub user_id: Option<i64>,
    pub display_name: String,
    pub edit_count: i64,
    pub last_seen: i64,
    pub is_local: bool,
}

impl Contributor {
    /// Project a DB-layer `ContributorRow` into the public-facing
    /// `Contributor` shape used by API responses.  Shared by both
    /// `populate_last_editor` (which picks the head) and the
    /// `post_contributors_handler` (which returns the full filtered list).
    pub fn from_row(row: sakka_db::post_contributors::ContributorRow) -> Self {
        Self {
            identity: row.identity,
            user_id: row.user_id,
            display_name: row.display_name.unwrap_or_default(),
            edit_count: row.edit_count,
            last_seen: row.last_seen,
            is_local: row.user_id.is_some(),
        }
    }
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct PostInfo {
    pub(super) slug: String,
    pub(super) title: String,
    pub(super) date: String,
    pub(super) tags: Vec<String>,
    pub(super) summary: Option<String>,
    /// Authored public credit, included by single-post reads.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) byline: Option<String>,
    pub(super) draft: bool,
    pub(super) content_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) publish_at: Option<String>,
    pub(super) visibility: PostVisibility,
    pub(super) sticky: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) parent_category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) parent_slug: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) license: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) cover: Option<String>,
    /// Unix timestamp (milliseconds) of the last file modification. Omitted when unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) modified: Option<i64>,
    /// Most recent contributor whose `public_contributions` is true (or a
    /// git-only contributor).  `None` when the post has no visible editors
    /// (no contributors yet, or all opted out).  Present on single-post
    /// reads; list endpoints omit it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_editor: Option<Contributor>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct PostFull {
    #[serde(flatten)]
    pub(super) info: PostInfo,
    pub(super) body: String,
    /// `publish_at` does not publish the post. Its author is told, and a site
    /// administrator who may write in its space.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) schedule_blocked: bool,
    /// The reader may change only the title, the text, the publication time and
    /// the draft state. A site administrator edits a blocked post of another
    /// author this way.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) limited_editing: bool,
}

/// How many posts a filtered list holds on all its pages.
#[derive(Serialize, schemars::JsonSchema)]
pub struct PostCount {
    pub(super) count: i64,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct PostEntry {
    #[serde(flatten)]
    pub info: PostInfo,
    pub space: String,
    pub category: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "sakka_db::post_documents::PostStatus")]
    pub status: Option<sakka_db::post_documents::PostStatus>,
    /// As in [`PostFull`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub limited_editing: bool,
}

#[derive(Deserialize, Default)]
pub struct CreatePost {
    pub(super) title: String,
    pub(super) date: Option<String>,
    pub(super) slug: Option<String>,
    pub(super) tags: Option<Vec<String>>,
    pub(super) summary: Option<String>,
    pub(super) byline: Option<String>,
    pub(super) draft: Option<bool>,
    pub(super) body: String,
    pub(super) publish_at: Option<String>,
    pub(super) visibility: Option<String>,
    pub(super) sticky: Option<bool>,
    pub(super) parent_category: Option<String>,
    pub(super) parent_slug: Option<String>,
    pub(super) license: Option<String>,
    pub(super) cover: Option<String>,
}

#[derive(Deserialize, Default)]
pub struct UpdatePost {
    pub(super) title: Option<String>,
    pub(super) slug: Option<String>,
    pub(super) tags: Option<Vec<String>>,
    pub(super) summary: Option<String>,
    pub(super) byline: Option<String>,
    pub(super) draft: Option<bool>,
    pub(super) body: Option<String>,
    pub(super) note: Option<String>,
    pub(super) date: Option<String>,
    pub(super) publish_at: Option<String>,
    /// `publish_at` schedules the post, also when it is the time that was
    /// blocked. Without this, sending the stored time back changes nothing.
    pub(super) reschedule: Option<bool>,
    pub(super) visibility: Option<String>,
    pub(super) sticky: Option<bool>,
    pub(super) parent_category: Option<String>,
    pub(super) parent_slug: Option<String>,
    pub(super) license: Option<String>,
    pub(super) cover: Option<String>,
    /// Store nothing when the post is something else by now.
    pub(super) expected_state: Option<ExpectedState>,
}

#[derive(Deserialize, Default)]
pub struct PostAccessQuery {
    /// Share token for anonymous access to private posts.
    pub token: Option<String>,
}

pub(crate) fn post_info(slug: String, fm: &Frontmatter) -> PostInfo {
    PostInfo {
        slug,
        title: fm.title.clone(),
        date: fm.date.clone(),
        tags: fm.tags.clone(),
        summary: fm.summary.clone(),
        byline: fm.byline.clone(),
        draft: fm.draft,
        content_type: fm.content_type.clone(),
        publish_at: fm.publish_at.clone(),
        visibility: fm.visibility,
        sticky: fm.sticky,
        parent_category: fm.parent_category.clone(),
        parent_slug: fm.parent_slug.clone(),
        license: fm.license.clone(),
        cover: fm.cover.clone(),
        modified: None,
        last_editor: None,
    }
}

impl PostEntry {
    /// The entry of a post without a document record. `schedule_blocked` says
    /// that its publication time does not publish it.
    pub(super) fn from_row(row: sakka_db::posts::PostRow, schedule_blocked: bool) -> Self {
        let tags: Vec<String> = serde_json::from_str(&row.tags).unwrap_or_default();
        PostEntry {
            status: Some(sakka_db::post_documents::file_status(
                row.draft,
                row.publish_at.as_deref(),
                schedule_blocked,
                sakka_content::dates::now_seconds(),
            )),
            info: PostInfo {
                slug: row.slug,
                title: row.title,
                date: row.date,
                tags,
                summary: row.summary,
                byline: None,
                draft: row.draft,
                content_type: row.content_type,
                publish_at: row.publish_at,
                visibility: row.visibility,
                sticky: row.sticky,
                parent_category: row.parent_category,
                parent_slug: row.parent_slug,
                license: row.license,
                cover: row.cover,
                modified: if row.file_mtime > 0 {
                    Some(row.file_mtime)
                } else {
                    None
                },
                last_editor: None,
            },
            space: row.space,
            category: row.category,
            limited_editing: false,
        }
    }
}
