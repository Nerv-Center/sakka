//! One entry per managed post write that locks an existing head, so a rule about
//! all of them is checked on all of them.
use super::*;
use crate::post_schedules::{ScheduleRequest, cancel_schedule, schedule_post};
use crate::publications::posts::{enqueue_post, enqueue_post_removal};
use crate::test_support::TestWriter;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum ManagedWrite {
    Save,
    SaveOnce,
    Restore,
    Move,
    Tombstone,
    AcceptProposal,
    Purge,
    Publish,
    Schedule,
    CancelSchedule,
    Removal,
}

pub(super) const ALL_WRITES: [ManagedWrite; 11] = [
    ManagedWrite::Save,
    ManagedWrite::SaveOnce,
    ManagedWrite::Restore,
    ManagedWrite::Move,
    ManagedWrite::Tombstone,
    ManagedWrite::AcceptProposal,
    ManagedWrite::Purge,
    ManagedWrite::Publish,
    ManagedWrite::Schedule,
    ManagedWrite::CancelSchedule,
    ManagedWrite::Removal,
];

impl ManagedWrite {
    /// Writes in `publications::posts` and `post_schedules`, which answer a non-blog
    /// space as denied. The document store answers it as invalid.
    pub(super) fn is_publication(self) -> bool {
        matches!(
            self,
            Self::Publish | Self::Schedule | Self::CancelSchedule | Self::Removal
        )
    }

    /// Writes that take a tombstoned head. The others answer it as missing.
    pub(super) fn takes_tombstones(self) -> bool {
        matches!(self, Self::Restore | Self::Purge | Self::Removal)
    }
}

#[derive(Clone)]
pub(super) struct Target {
    pub(super) post: String,
    document: DocumentDraft,
    proposal: String,
}

impl Target {
    /// The same write aimed at a post that does not exist.
    pub(super) fn with_unknown_post(self) -> Self {
        Self {
            post: uuid::Uuid::new_v4().to_string(),
            ..self
        }
    }
}

/// Purge needs the site administrator role, so the owner in these tests holds it.
/// A grant is still required: the role does not stand in for one.
pub(super) async fn admin_owner() -> (crate::Pool, TestWriter) {
    let (p, owner) = fixture().await;
    sqlx::query(sq("UPDATE users SET role='admin' WHERE id=$1"))
        .bind(owner.user_id)
        .execute(&p)
        .await
        .unwrap();
    (p, owner)
}

pub(super) fn schedule_request(due_at: &str) -> ScheduleRequest {
    ScheduleRequest {
        expected_revision: "2".into(),
        expected_schedule_version: None,
        due_at: due_at.into(),
        request_id: uuid::Uuid::new_v4().to_string(),
    }
}

/// A post in `news` at revision 2, in the state `write` needs to succeed.
pub(super) async fn prepare(
    p: &crate::Pool,
    owner: &TestWriter,
    write: ManagedWrite,
    slug: &str,
) -> Target {
    let created = create_document(
        p,
        owner.grant(),
        CreateDocumentRequest {
            slug: Some(slug.into()),
            ..request()
        },
    )
    .await
    .unwrap();
    let mut changed = created.document.clone();
    changed.body.push_str("Changed\n");
    let saved = save_document(p, owner.grant(), &created.post_id, "1", changed, None)
        .await
        .unwrap();
    let post = saved.post_id;
    let mut proposal = String::new();
    match write {
        ManagedWrite::AcceptProposal => {
            let external = RAW.replace("Original", "External");
            let mut tx = crate::content_references::begin_write(p).await.unwrap();
            proposals::observe_in(&mut tx, &post, &saved.location, &external)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            proposal = hash(external.as_bytes());
        }
        ManagedWrite::Purge => {
            tombstone_document(p, owner.grant(), &post, "2")
                .await
                .unwrap();
        }
        ManagedWrite::CancelSchedule => {
            schedule_post(
                p,
                owner.grant(),
                &post,
                schedule_request("2099-01-01T00:00:00Z"),
            )
            .await
            .unwrap();
        }
        _ => {}
    }
    Target {
        post,
        document: saved.document,
        proposal,
    }
}

/// Run `write` against a post `prepare` set up for it.
pub(super) async fn run(
    p: &crate::Pool,
    actor: GrantActor<'_>,
    write: ManagedWrite,
    target: &Target,
) -> Result<(), DocumentError> {
    let post = target.post.as_str();
    let request_id = uuid::Uuid::new_v4().to_string();
    match write {
        ManagedWrite::Save => save_document(p, actor, post, "2", target.document.clone(), None)
            .await
            .map(drop),
        ManagedWrite::SaveOnce => save_document_once(
            p,
            actor,
            post,
            "2",
            &request_id,
            target.document.clone(),
            SaveMode::default(),
            None,
        )
        .await
        .map(drop),
        ManagedWrite::Restore => restore_revision(p, actor, post, "2", "1").await.map(drop),
        ManagedWrite::Move => {
            let location = PostLocation {
                space: "news".into(),
                category: "moved".into(),
                slug: post.into(),
            };
            move_document(p, actor, post, "2", location).await.map(drop)
        }
        ManagedWrite::Tombstone => tombstone_document(p, actor, post, "2").await,
        ManagedWrite::AcceptProposal => {
            accept_external_proposal(p, actor, post, &target.proposal, "2")
                .await
                .map(drop)
        }
        ManagedWrite::Purge => purge_retained_document(p, actor, post, "2").await,
        ManagedWrite::Publish => enqueue_post(p, actor, post, "2", &request_id)
            .await
            .map(drop),
        ManagedWrite::Schedule => {
            schedule_post(p, actor, post, schedule_request("2099-01-01T00:00:00Z"))
                .await
                .map(drop)
        }
        ManagedWrite::CancelSchedule => cancel_schedule(p, actor, post, "1").await.map(drop),
        ManagedWrite::Removal => enqueue_post_removal(p, actor, post, "2", &request_id)
            .await
            .map(drop),
    }
}
