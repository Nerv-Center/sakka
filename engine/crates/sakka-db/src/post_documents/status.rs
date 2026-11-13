//! Current live state, draft differences and publisher identity for authorized reads.
//! File status needs no record; this module neither authorizes callers nor writes data.
use crate::content_references::Connection;
use crate::post_documents::DocumentError;
use crate::post_documents::storage::{HEAD_COLUMNS, Head};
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
    let mut status = file_status(true, None, chrono::Utc::now().timestamp());
    if let Some(version) = head.live_version {
        let live: StoredLive = sqlx::query_as(sq("SELECT v.version,v.draft,v.raw_post,v.publish_hash,v.published_at,u.id AS person_id,COALESCE(u.display_name,u.username) AS person_name FROM post_document_versions v LEFT JOIN users u ON u.id=v.published_by WHERE v.post_id=$1 AND v.version=$2"))
            .bind(post).bind(version).fetch_optional(&mut *conn).await?
            .ok_or(DocumentError::Missing)?;
        let envelope = SourceEnvelope::parse(live.raw_post)?;
        status = file_status(
            live.draft,
            envelope.metadata().publish_at.as_deref(),
            chrono::Utc::now().timestamp(),
        );
        let draft_hash = match head.draft_publish_hash {
            Some(hash) => hash,
            None => {
                let raw: String = sqlx::query_scalar(sq(
                    "SELECT raw_post FROM post_document_revisions WHERE post_id=$1 AND revision=$2",
                ))
                .bind(post)
                .bind(head.draft_revision)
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
    let due: Option<String> = sqlx::query_scalar(sq(
        "SELECT due_at FROM post_document_schedules WHERE post_id=$1 AND state='waiting'",
    ))
    .bind(post)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(due) = due {
        status.state = PostState::Scheduled;
        status.scheduled_for = Some(due);
    }
    status.draft_saved_at = sqlx::query_scalar(sq(
        "SELECT saved_at FROM post_document_draft_slots WHERE post_id=$1 ORDER BY slot DESC LIMIT 1",
    ))
    .bind(post)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(status)
}
