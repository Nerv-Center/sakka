//! Retry-safe source saves reference immutable revisions rather than another editable document.
use super::*;
#[derive(sqlx::FromRow)]
struct Receipt {
    revision: i64,
    request_hash: String,
    published_revision: Option<i64>,
    schedule_json: Option<String>,
}
/// The publication of a post as a request read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PublicationState {
    /// A publication is queued or being built.
    pub is_pending: bool,
    pub live_version: Option<i64>,
}

/// Commit the immutable source and its exact acknowledgement reference together.
pub async fn save_document_once(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    expected: &str,
    request: &str,
    document: DocumentDraft,
    mode: SaveMode,
    title_slug: Option<String>,
) -> Result<PostDocumentState, DocumentError> {
    save_document_once_audited(
        pool, actor, post, expected, request, document, mode, title_slug, None, None,
    )
    .await
}

/// [`save_document_once`] that also commits `audit`, by the checked actor,
/// with a new revision, on the post's address after the save. A replayed
/// request changes nothing and writes no row. Nothing is stored when the
/// publication of the post is no longer the `judged` one, which is
/// [`DocumentError::PublishingInProgress`] while one waits.
pub async fn save_document_once_audited(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    expected: &str,
    request: &str,
    document: DocumentDraft,
    mode: SaveMode,
    title_slug: Option<String>,
    audit: Option<crate::audit::PostEntry<'_>>,
    judged: Option<PublicationState>,
) -> Result<PostDocumentState, DocumentError> {
    valid_id(post)?;
    valid_id(request)?;
    let expected = revision(expected)?;
    let mut tx = begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    let actor = WriteActor::hold(&mut tx, actor).await?;
    let mut head = lock_writable_head(&mut tx, &actor, post, HeadScope::Active).await?;
    let request_hash = hash(
        &serde_json::to_vec(&(expected, &document, &mode, &title_slug))
            .map_err(|e| DocumentError::Storage(e.into()))?,
    );
    let receipt:Option<Receipt>=sqlx::query_as(sq("SELECT revision,request_hash,published_revision,schedule_json FROM post_document_save_receipts WHERE post_id=$1 AND actor_id=$2 AND request_id=$3"))
 .bind(post).bind(actor.user_id()).bind(request).fetch_optional(&mut **tx).await?;
    if let Some(receipt) = receipt {
        if receipt.request_hash != request_hash {
            return Err(DocumentError::Conflict);
        }
        let location:(String,String,String)=sqlx::query_as(sq("SELECT space,category,slug FROM post_document_revisions WHERE post_id=$1 AND revision=$2"))
   .bind(post).bind(receipt.revision).fetch_one(&mut **tx).await?;
        head.space = location.0;
        head.category = location.1;
        head.slug = location.2;
        head.published_revision = receipt.published_revision;
        let mut result = state_at(&mut tx, &head, receipt.revision).await?;
        result.schedule = receipt
            .schedule_json
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|e| DocumentError::Storage(e.into()))?;
        tx.commit().await?;
        return Ok(result);
    }
    // A newer working draft is refused below, as a conflict.
    if let Some(judged) = judged
        && head.draft_revision == expected
    {
        let now = PublicationState {
            is_pending: publishing_in(&mut tx, post).await?,
            live_version: head.live_version,
        };
        if now != judged {
            return Err(if now.is_pending {
                DocumentError::PublishingInProgress
            } else {
                DocumentError::PublicationChanged
            });
        }
    }
    let result = crate::post_documents::mutations::save_authorized_in(
        &mut tx,
        &actor,
        &mut head,
        expected,
        document,
        &mode,
        None,
        title_slug.as_deref(),
    )
    .await?;
    let schedule = result
        .schedule
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|e| DocumentError::Storage(e.into()))?;
    sqlx::query(sq("INSERT INTO post_document_save_receipts(post_id,actor_id,request_id,request_hash,revision,published_revision,schedule_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)"))
  .bind(post).bind(actor.user_id()).bind(request).bind(request_hash).bind(head.draft_revision).bind(head.published_revision).bind(schedule).bind(sakka_content::dates::now_seconds()).execute(&mut **tx).await?;
    if let Some(entry) = audit {
        entry
            .log_in(
                &mut tx,
                actor.account_id(),
                &head.space,
                &head.category,
                &head.slug,
            )
            .await
            .map_err(DocumentError::Storage)?;
    }
    tx.commit().await?;
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{cleanup, pool};
    async fn setup() -> (Pool, crate::test_support::TestWriter, PostDocumentState) {
        let p = pool().await;
        sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
            .execute(&p)
            .await
            .unwrap();
        let actor = crate::test_support::writer(
            &p,
            crate::users::create(&p, "save-owner", "fake", crate::users::Role::User)
                .await
                .unwrap(),
        )
        .await;
        crate::permissions::set(&p, actor.user_id, "news", "author")
            .await
            .unwrap();
        let document = SourceEnvelope::parse(
            r#"---
title = "Source" # keep
date = "2026-10-27"
unknown = 17
---
Original 😀
"#
            .replace('\n', "\r\n"),
        )
        .unwrap()
        .draft();
        let state = create_document(
            &p,
            actor.grant(),
            CreateDocumentRequest {
                mode: crate::post_documents::SaveMode {
                    kind: crate::post_documents::SaveKind::Explicit,
                    edit_session: None,
                    schedule_version: None,
                },
                space: "news".into(),
                category: "articles".into(),
                slug: Some("source".into()),
                title_slug: None,
                request_id: uuid::Uuid::new_v4().to_string(),
                draft_session_id: uuid::Uuid::new_v4().to_string(),
                document,
            },
        )
        .await
        .unwrap();
        (p, actor, state)
    }
    #[tokio::test]
    async fn saved_put_retry_returns_the_original_ack_after_later_private_save() {
        let (p, a, first) = setup().await;
        let request = uuid::Uuid::new_v4().to_string();
        let mut wanted = first.document.clone();
        wanted.body = "Saved A 😀\r\n".into();
        let ack = save_document_once(
            &p,
            a.grant(),
            &first.post_id,
            "1",
            &request,
            wanted.clone(),
            SaveMode::default(),
            None,
        )
        .await
        .unwrap();
        assert_eq!(ack.draft_revision, "2");
        let mut later = ack.document.clone();
        later.body = "Later private B\n".into();
        save_document(&p, a.grant(), &first.post_id, "2", later, None)
            .await
            .unwrap();
        let replay = save_document_once(
            &p,
            a.grant(),
            &first.post_id,
            "1",
            &request,
            wanted.clone(),
            SaveMode::default(),
            None,
        )
        .await
        .unwrap();
        assert_eq!(replay, ack);
        assert_eq!(
            get_document(&p, &a.reader(), &first.post_id)
                .await
                .unwrap()
                .document
                .body,
            "Later private B\n"
        );
        wanted.body = "Forged reuse".into();
        assert!(matches!(
            save_document_once(
                &p,
                a.grant(),
                &first.post_id,
                "1",
                &request,
                wanted,
                SaveMode::default(),
                None
            )
            .await,
            Err(DocumentError::Conflict)
        ));
        crate::permissions::set(&p, a.user_id, "news", "reader")
            .await
            .unwrap();
        assert!(matches!(
            save_document_once(
                &p,
                a.grant(),
                &first.post_id,
                "1",
                &request,
                first.document,
                SaveMode::default(),
                None
            )
            .await,
            Err(DocumentError::Denied)
        ));
        cleanup(p).await;
    }
    #[tokio::test]
    async fn saved_put_noop_has_an_immutable_retry_ack() {
        let (p, a, first) = setup().await;
        let request = uuid::Uuid::new_v4().to_string();
        let ack = save_document_once(
            &p,
            a.grant(),
            &first.post_id,
            "1",
            &request,
            first.document.clone(),
            SaveMode::default(),
            None,
        )
        .await
        .unwrap();
        assert_eq!(ack.draft_revision, "1");
        let mut later = ack.document.clone();
        later.metadata.title = "Later title".into();
        save_document(&p, a.grant(), &first.post_id, "1", later, None)
            .await
            .unwrap();
        assert_eq!(
            save_document_once(
                &p,
                a.grant(),
                &first.post_id,
                "1",
                &request,
                first.document,
                SaveMode::default(),
                None
            )
            .await
            .unwrap(),
            ack
        );
        cleanup(p).await;
    }
    #[tokio::test]
    async fn saved_put_rejects_invalid_request_ids_before_mutating_source() {
        let (p, a, first) = setup().await;
        let mut wanted = first.document.clone();
        wanted.body = "Must not save".into();
        assert!(matches!(
            save_document_once(
                &p,
                a.grant(),
                &first.post_id,
                "1",
                "not-a-request-id",
                wanted,
                SaveMode::default(),
                None,
            )
            .await,
            Err(DocumentError::Invalid(_))
        ));
        assert_eq!(
            get_document(&p, &a.reader(), &first.post_id).await.unwrap(),
            first
        );
        cleanup(p).await;
    }
}
