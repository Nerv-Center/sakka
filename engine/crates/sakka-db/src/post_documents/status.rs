//! Shared record status from live metadata, draft identity and schedules.
//! File status needs no record; this module neither authorizes callers nor writes data.
use crate::content_references::Connection;
use crate::post_documents::storage::Head;
use crate::post_documents::{DocumentError, PostSchedule, PostScheduleState, schedule_blocked};
use crate::sq;
use sakka_content::content::source_envelope::SourceEnvelope;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PostState {
    Published,
    Draft,
    Scheduled,
    // Not a draft, but `publish_at` holds text that is not a time, which
    // hides the post until it is fixed. A plain comment keeps the schema a
    // flat string enum.
    InvalidPublishAt,
    // Its publication time does not publish it, now or later. The post needs a
    // new time or to be published.
    ScheduleBlocked,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Person {
    pub id: i64,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LiveInfo {
    pub version: i64,
    pub published_at: i64,
    pub published_by: Option<Person>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PostStatus {
    pub state: PostState,
    pub scheduled_for: Option<String>,
    /// The stored `publish_at` text when `state` is `InvalidPublishAt`.
    pub invalid_publish_at: Option<String>,
    pub draft_differs: bool,
    pub live_changed: bool,
    pub live: Option<LiveInfo>,
    pub draft_saved_at: Option<i64>,
}

/// The status of a post without a document record. `schedule_blocked` says
/// that `publish_at` does not publish it (`post_schedules::refused_schedule_at`).
pub fn file_status(
    draft: bool,
    publish_at: Option<&str>,
    schedule_blocked: bool,
    now: i64,
) -> PostStatus {
    let scheduled_for = publish_at.filter(|at| {
        sakka_content::dates::parse_rfc3339(at).is_ok_and(|at| at.unix_parts() > (now, 0))
    });
    let invalid = publish_at.filter(|at| sakka_content::content::publish_at::is_invalid(at));
    let (state, scheduled_for, invalid_publish_at) = if schedule_blocked {
        (
            PostState::ScheduleBlocked,
            publish_at.map(str::to_owned),
            None,
        )
    } else if draft {
        (PostState::Draft, None, None)
    } else if let Some(text) = invalid {
        (PostState::InvalidPublishAt, None, Some(text.to_owned()))
    } else if let Some(at) = scheduled_for {
        (PostState::Scheduled, Some(at.to_owned()), None)
    } else {
        (PostState::Published, None, None)
    };
    PostStatus {
        state,
        scheduled_for,
        invalid_publish_at,
        draft_differs: false,
        live_changed: false,
        live: None,
        draft_saved_at: None,
    }
}

pub(crate) struct LiveStatusInput<'a> {
    pub version: i64,
    /// [`schedule_blocked::LIVE_DRAFT`].
    pub draft: bool,
    /// The post was taken off the site, and no build has replaced this version.
    pub withdrawn: bool,
    pub publish_at: Option<&'a str>,
    pub publish_hash: &'a str,
    pub published_at: i64,
    pub published_by: Option<Person>,
}

pub(crate) struct StatusInput<'a> {
    pub live: Option<LiveStatusInput<'a>>,
    pub draft_publish_hash: Option<&'a str>,
    pub live_version: Option<i64>,
    pub base_version: Option<i64>,
    pub waiting_due_at: Option<&'a str>,
    /// The time `schedule_blocked::managed_time` gives.
    pub blocked_at: Option<&'a str>,
    pub draft_saved_at: Option<i64>,
}

pub(crate) fn status_from(input: StatusInput<'_>, now: i64) -> PostStatus {
    let mut status = file_status(true, None, false, now);
    if let Some(live) = input.live {
        status = file_status(live.draft, live.publish_at, false, now);
        status.draft_differs = input.draft_publish_hash != Some(live.publish_hash);
        status.live_changed = status.draft_differs && input.live_version != input.base_version;
        // Readers have no version of it, so publishing even the same text shows it.
        status.draft_differs |= live.withdrawn && !live.draft;
        status.live = Some(LiveInfo {
            version: live.version,
            published_at: live.published_at,
            published_by: live.published_by,
        });
    }
    let schedule = match (input.waiting_due_at, input.blocked_at) {
        (Some(due), _) => Some((PostState::Scheduled, due)),
        (None, Some(due)) => Some((PostState::ScheduleBlocked, due)),
        (None, None) => None,
    };
    if let Some((state, due)) = schedule {
        status.state = state;
        status.scheduled_for = Some(due.to_owned());
        status.invalid_publish_at = None;
    }
    status.draft_saved_at = input.draft_saved_at;
    status
}

#[derive(sqlx::FromRow)]
struct StoredLive {
    version: i64,
    raw_post: String,
    publish_hash: String,
    published_at: i64,
    person_id: Option<i64>,
    person_name: Option<String>,
}

/// What the tables beside the head say of a post.
#[derive(sqlx::FromRow)]
struct Placed {
    live_draft: Option<bool>,
    withdrawn: bool,
    row_publish_at: Option<String>,
    blocked_at: Option<String>,
}

pub(crate) async fn status_for(
    conn: &mut Connection,
    head: &Head,
    revision: i64,
    schedule: Option<&PostSchedule>,
    now: i64,
) -> Result<PostStatus, DocumentError> {
    let post = &head.post_id;
    let stored_live: StoredLive;
    let live_envelope;
    let draft_hash;
    let placed: Placed = sqlx::query_as(sq(&format!(
        "SELECT {} AS live_draft,gone.post_id IS NOT NULL AS withdrawn,lp.publish_at AS row_publish_at,{} AS blocked_at FROM post_document_heads h {} WHERE h.post_id=$1",
        schedule_blocked::LIVE_DRAFT,
        schedule_blocked::managed_time(),
        schedule_blocked::LIVE_JOINS
    )))
    .bind(post)
    .fetch_one(&mut *conn)
    .await?;
    let live = if let Some(version) = head.live_version {
        stored_live = sqlx::query_as(sq("SELECT v.version,v.raw_post,v.publish_hash,v.published_at,u.id AS person_id,COALESCE(u.display_name,u.username) AS person_name FROM post_document_versions v LEFT JOIN users u ON u.id=v.published_by WHERE v.post_id=$1 AND v.version=$2"))
            .bind(post).bind(version).fetch_optional(&mut *conn).await?
            .ok_or(DocumentError::Missing)?;
        live_envelope = SourceEnvelope::parse(stored_live.raw_post)?;
        let cached_hash = if revision == head.draft_revision {
            head.draft_publish_hash.as_ref()
        } else {
            None
        };
        draft_hash = Some(match cached_hash {
            Some(hash) => hash.clone(),
            None => {
                let raw: String = sqlx::query_scalar(sq(
                    "SELECT raw_post FROM post_document_revisions WHERE post_id=$1 AND revision=$2",
                ))
                .bind(post)
                .bind(revision)
                .fetch_one(&mut *conn)
                .await?;
                crate::post_documents::publish_hash(&SourceEnvelope::parse(raw)?)?
            }
        });
        Some(LiveStatusInput {
            version: stored_live.version,
            draft: placed.live_draft.unwrap_or_default(),
            withdrawn: placed.withdrawn,
            publish_at: if placed.withdrawn {
                placed.row_publish_at.as_deref()
            } else {
                live_envelope.metadata().publish_at.as_deref()
            },
            publish_hash: &stored_live.publish_hash,
            published_at: stored_live.published_at,
            published_by: stored_live
                .person_id
                .zip(stored_live.person_name)
                .map(|(id, name)| Person { id, name }),
        })
    } else {
        draft_hash = None;
        None
    };
    let draft_saved_at = Some(
        sqlx::query_scalar(sq(
            "SELECT created_at FROM post_document_revisions WHERE post_id=$1 AND revision=$2",
        ))
        .bind(post)
        .bind(revision)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or(DocumentError::Missing)?,
    );
    Ok(status_from(
        StatusInput {
            live,
            draft_publish_hash: draft_hash.as_deref(),
            live_version: head.live_version,
            base_version: head.base_version,
            waiting_due_at: schedule
                .filter(|s| s.state == PostScheduleState::Waiting)
                .map(|s| s.due_at.as_str()),
            blocked_at: placed.blocked_at.as_deref(),
            draft_saved_at,
        },
        now,
    ))
}
