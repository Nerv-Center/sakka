//! What a save says the post was when its sender last read it.
//!
//! The draft state, publication time, visibility and block of a post change
//! without the sender: other tabs, administrators, the scheduler. A save of a
//! file post, or of a public post of the document store, is stored only while
//! they are still what the sender knows. For any other post of the document
//! store only the draft state is compared, see [`ExpectedState`], and text is
//! stored even when that differs after a first publication that failed: no other
//! answer could tell the sender that the post is a draft again. These checks
//! read the post and store nothing.
use crate::api::ApiError;
use crate::api::access::{PostAccess, tells_of_block};
use crate::api::posts::{Frontmatter, PostInfo, UpdatePost};
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use sakka_content::content::post_visibility::PostVisibility;
use sakka_db::post_documents::PostLocation;
use serde::{Deserialize, Serialize};

/// The state that the sender was told last, by reading the post or by the answer
/// to a save. For a post of the document store that is not public only `draft`
/// counts, and such a post is a draft: reading it tells the settings of its live
/// copy or nothing, and a save changes its working draft. A sender that takes a
/// post that was never public for published may still save its text, and learns
/// from the answer that it is a draft.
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

    /// Makes the answer to a save name this state. Returns whether it is blocked.
    pub(super) fn repeat_in(&self, answer: &mut PostInfo) -> bool {
        answer.draft = self.draft;
        answer.publish_at = self.publish_at.clone().filter(|time| !time.is_empty());
        answer.visibility = PostVisibility::from_stored(&self.visibility);
        self.schedule_blocked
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

    /// Whether the sender takes the post for a draft. A save that expects
    /// nothing counts as if it did.
    pub(super) fn expects_draft(&self) -> bool {
        self.expected_state
            .as_ref()
            .is_none_or(|expected| expected.draft)
    }

    /// Whether the save changes more than the text of a post whose working draft
    /// has the settings `stored`. A sender that names no state changes the draft
    /// state whenever it sends one.
    pub(super) fn changes_state(&self, stored: &Frontmatter) -> bool {
        let (draft, publish_at, visibility) = match &self.expected_state {
            Some(known) => (
                Some(known.draft),
                &known.publish_at,
                known.visibility.as_str(),
            ),
            None => (None, &stored.publish_at, stored.visibility.as_str()),
        };
        self.draft.is_some_and(|sent| Some(sent) != draft)
            || self
                .publish_at
                .as_ref()
                .is_some_and(|sent| sent != publish_at.as_deref().unwrap_or_default())
            || self
                .visibility
                .as_ref()
                .is_some_and(|sent| sent != visibility)
    }

    /// The save without the draft state, the time and the visibility.
    pub(super) fn text_only(self) -> Self {
        Self {
            draft: None,
            publish_at: None,
            visibility: None,
            ..self
        }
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

    /// [`Self::without_expected`] for a post that is not public and whose working
    /// draft has the visibility `stored`, which the sender may not know: reading
    /// the post tells the one of its live copy. Only a sender that asks for a
    /// wider visibility than it knows gets one, else the narrower of its own and
    /// `stored` is kept.
    pub(super) fn without_expected_of_draft(self, stored: PostVisibility) -> Self {
        let Some(expected) = &self.expected_state else {
            return self;
        };
        let known = PostVisibility::from_stored(&expected.visibility);
        let visibility = match self.visibility.clone() {
            None => Some(known.narrower(stored).to_string()),
            Some(sent) => match PostVisibility::parse(&sent) {
                Some(value) if value.narrower(known) == value => {
                    Some(value.narrower(stored).to_string())
                }
                // Stored as sent, or refused where the request is applied.
                _ => Some(sent),
            },
        };
        Self {
            visibility,
            ..self.without_expected()
        }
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
