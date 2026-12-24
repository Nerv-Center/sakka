//! What a save says the post was when its sender last read it.
//!
//! The draft state, publication time, visibility and block of a post change
//! without the sender: other tabs, administrators, the scheduler. The save is
//! stored only while they are still what the sender knows. These checks read
//! the post and store nothing.
use crate::api::ApiError;
use crate::api::access::{PostAccess, tells_of_block};
use crate::api::posts::{Frontmatter, PostInfo, UpdatePost};
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use sakka_db::post_documents::PostLocation;
use serde::{Deserialize, Serialize};

#[derive(Clone, Deserialize)]
pub struct ExpectedState {
    draft: bool,
    /// Compared as stored text; an empty one is the same as none.
    publish_at: Option<String>,
    visibility: String,
    /// As the sender was told, see [`tells_of_block`].
    #[serde(default)]
    schedule_blocked: bool,
}

impl ExpectedState {
    fn is(&self, stored: &Frontmatter, schedule_blocked: bool) -> bool {
        let time = |value: &Option<String>| value.clone().filter(|time| !time.is_empty());
        self.draft == stored.draft
            && time(&self.publish_at) == time(&stored.publish_at)
            && self.visibility == stored.visibility.as_str()
            && self.schedule_blocked == schedule_blocked
    }
}

/// Who saves the post, and why they may.
#[derive(Clone, Copy)]
pub(super) struct Sender {
    pub(super) user: i64,
    pub(super) access: Option<PostAccess>,
}

impl UpdatePost {
    /// Whether the post at `location` with the settings `stored` is what the
    /// sender expects. A save that expects nothing always is.
    pub(super) async fn expects(
        &self,
        conn: &mut sakka_db::content_references::Connection,
        sender: Sender,
        location: &PostLocation,
        stored: &Frontmatter,
    ) -> Result<bool, ApiError> {
        let Some(expected) = &self.expected_state else {
            return Ok(true);
        };
        let blocked = is_told(conn, sender, location, stored).await?;
        Ok(expected.is(stored, blocked))
    }

    /// [`Self::expects`] for a post whose block the caller knows.
    pub(super) fn expects_state(&self, stored: &Frontmatter, schedule_blocked: bool) -> bool {
        self.expected_state
            .as_ref()
            .is_none_or(|expected| expected.is(stored, schedule_blocked))
    }

    /// The save without what the post already has. The time counts as sent when
    /// the draft state changes: a draft that is turned off without one is
    /// published at once.
    pub(super) fn without_expected(mut self) -> Self {
        let Some(expected) = &self.expected_state else {
            return self;
        };
        if self.draft == Some(expected.draft) {
            self.draft = None;
        }
        let time = expected.publish_at.as_deref().unwrap_or_default();
        if self.draft.is_none() && self.publish_at.as_deref() == Some(time) {
            self.publish_at = None;
        }
        if self.visibility.as_ref() == Some(&expected.visibility) {
            self.visibility = None;
        }
        self
    }
}

/// Whether the sender is told that the time of the post does not publish it.
pub(super) async fn is_told(
    conn: &mut sakka_db::content_references::Connection,
    sender: Sender,
    location: &PostLocation,
    stored: &Frontmatter,
) -> Result<bool, ApiError> {
    match sender.access {
        Some(access) => {
            let time = stored.publish_at.as_deref();
            tells_of_block(conn, sender.user, access, location, time).await
        }
        None => Ok(false),
    }
}

/// A post as a save left it.
#[derive(Serialize, schemars::JsonSchema)]
pub struct SavedPost {
    #[serde(flatten)]
    pub(super) info: PostInfo,
    /// As in `PostFull`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) schedule_blocked: bool,
}

/// The answer to a save.
pub enum SaveAnswer {
    Stored(Box<SavedPost>),
    /// The post is not what the sender expects, and nothing was stored.
    Changed,
}

impl SaveAnswer {
    pub(super) fn stored(info: PostInfo, schedule_blocked: bool) -> Self {
        Self::Stored(Box::new(SavedPost {
            info,
            schedule_blocked,
        }))
    }
}

impl IntoResponse for SaveAnswer {
    fn into_response(self) -> Response {
        match self {
            Self::Stored(post) => Json(post).into_response(),
            Self::Changed => (
                StatusCode::CONFLICT,
                Json(serde_json::json!({
                    "code": "post_changed",
                    "error": "The post has changed in the meantime. Your changes are not saved yet.",
                })),
            )
                .into_response(),
        }
    }
}
