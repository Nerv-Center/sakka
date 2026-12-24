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
use sakka_content::content::post_visibility::PostVisibility;
use sakka_db::post_documents::PostLocation;
use serde::{Deserialize, Serialize};

/// The state that the sender was told last, by reading the post or by the answer
/// to a save. For a post of the document store that is not public only `draft`
/// counts, and such a post is a draft: reading it tells the settings of its live
/// copy or nothing, and a save changes its working draft.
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

    /// The save without what the sender knows the post to have. When the draft
    /// state changes, time and visibility count as sent. A draft that is turned
    /// off without a time is published at once, and it gets the visibility that
    /// the sender knows: the stored working draft may have another one.
    pub(super) fn without_expected(mut self) -> Self {
        let Some(expected) = &self.expected_state else {
            return self;
        };
        if self.draft == Some(expected.draft) {
            self.draft = None;
        }
        if self.draft.is_some() {
            let known = &expected.visibility;
            self.visibility.get_or_insert_with(|| known.clone());
            return self;
        }
        let time = expected.publish_at.as_deref().unwrap_or_default();
        if self.publish_at.as_deref() == Some(time) {
            self.publish_at = None;
        }
        if self.visibility.as_ref() == Some(&expected.visibility) {
            self.visibility = None;
        }
        self
    }

    /// [`Self::without_expected`] for a post that is not public and whose working
    /// draft has the visibility `stored`. A sender that changes neither the draft
    /// state nor the visibility may know the one of the live copy. The narrower
    /// of both is stored, so that the answer never names a wider one than the
    /// sender knew.
    pub(super) fn without_expected_of_draft(self, stored: PostVisibility) -> Self {
        let mut save = self.without_expected();
        if let Some(expected) = &save.expected_state
            && save.draft.is_none()
            && save.visibility.is_none()
        {
            let known = PostVisibility::from_stored(&expected.visibility);
            save.visibility = Some(known.narrower(stored).to_string());
        }
        save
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
