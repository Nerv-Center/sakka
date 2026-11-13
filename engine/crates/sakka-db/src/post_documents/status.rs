//! Revision-specific draft status with current live state and publisher identity.
//! File status needs no record; this module neither authorizes callers nor writes data.
use crate::content_references::Connection;
use crate::post_documents::storage::{HEAD_COLUMNS, Head, schedule_at};
use crate::post_documents::{DocumentError, PostSchedule, PostScheduleState};
use crate::sq;
use sakka_content::content::source_envelope::SourceEnvelope;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PostState {
    Published,
    Draft,
    Scheduled,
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
    pub draft_differs: bool,
    pub live_changed: bool,
    pub live: Option<LiveInfo>,
    pub draft_saved_at: Option<i64>,
}

pub fn file_status(draft: bool, publish_at: Option<&str>, now: i64) -> PostStatus {
    let scheduled_for = publish_at.filter(|at| {
        chrono::DateTime::parse_from_rfc3339(at)
            .is_ok_and(|at| (at.timestamp(), at.timestamp_subsec_nanos()) > (now, 0))
    });
    let (state, scheduled_for) = if draft {
        (PostState::Draft, None)
    } else if let Some(at) = scheduled_for {
        (PostState::Scheduled, Some(at.to_owned()))
    } else {
        (PostState::Published, None)
    };
    PostStatus {
        state,
        scheduled_for,
        draft_differs: false,
        live_changed: false,
        live: None,
        draft_saved_at: None,
    }
}

#[derive(sqlx::FromRow)]
struct StoredLive {
    version: i64,
    draft: bool,
    raw_post: String,
    publish_hash: String,
    published_at: i64,
    person_id: Option<i64>,
    person_name: Option<String>,
}

#[allow(dead_code)]
pub(crate) async fn status_in(
    conn: &mut Connection,
    post: &str,
) -> Result<PostStatus, DocumentError> {
    let head: Head = sqlx::query_as(sq(&format!(
        "SELECT {HEAD_COLUMNS} FROM post_document_heads WHERE post_id=$1"
    )))
    .bind(post)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(DocumentError::Missing)?;
    let schedule = schedule_at(conn, post).await?;
    status_for(
        conn,
        &head,
        head.draft_revision,
        schedule.as_ref(),
        chrono::Utc::now().timestamp(),
    )
    .await
}

pub(crate) async fn status_for(
    conn: &mut Connection,
    head: &Head,
    revision: i64,
    schedule: Option<&PostSchedule>,
    now: i64,
) -> Result<PostStatus, DocumentError> {
    let post = &head.post_id;
    let mut status = file_status(true, None, now);
    if let Some(version) = head.live_version {
        let live: StoredLive = sqlx::query_as(sq("SELECT v.version,v.draft,v.raw_post,v.publish_hash,v.published_at,u.id AS person_id,COALESCE(u.display_name,u.username) AS person_name FROM post_document_versions v LEFT JOIN users u ON u.id=v.published_by WHERE v.post_id=$1 AND v.version=$2"))
            .bind(post).bind(version).fetch_optional(&mut *conn).await?
            .ok_or(DocumentError::Missing)?;
        let envelope = SourceEnvelope::parse(live.raw_post)?;
        status = file_status(live.draft, envelope.metadata().publish_at.as_deref(), now);
        let cached_hash = if revision == head.draft_revision {
            head.draft_publish_hash.as_ref()
        } else {
            None
        };
        let draft_hash = match cached_hash {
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
        };
        status.draft_differs = draft_hash != live.publish_hash;
        status.live_changed = status.draft_differs && head.live_version != head.base_version;
        status.live = Some(LiveInfo {
            version: live.version,
            published_at: live.published_at,
            published_by: live
                .person_id
                .zip(live.person_name)
                .map(|(id, name)| Person { id, name }),
        });
    }
    if let Some(schedule) = schedule.filter(|s| s.state == PostScheduleState::Waiting) {
        status.state = PostState::Scheduled;
        status.scheduled_for = Some(schedule.due_at.clone());
    }
    status.draft_saved_at = Some(
        sqlx::query_scalar(sq(
            "SELECT created_at FROM post_document_revisions WHERE post_id=$1 AND revision=$2",
        ))
        .bind(post)
        .bind(revision)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or(DocumentError::Missing)?,
    );
    Ok(status)
}
