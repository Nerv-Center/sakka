//! Authorized authoring lists and revision reads; list pages never load source bodies.
use super::*;
use serde::Serialize;
use sqlx::FromRow;

#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PostDocumentSummary {
    pub post_id: String,
    pub location: PostLocation,
    pub draft_revision: String,
    pub published_revision: Option<String>,
}
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RevisionSummary {
    pub revision: String,
    pub location: PostLocation,
    pub source_hash: String,
    pub created_by: i64,
    pub created_at: i64,
}
/// Metadata for a retained identity; full source is available only through an authorized revision read.
pub struct RetainedDocumentSummary {
    pub post_id: String,
    pub location: PostLocation,
    pub revision: String,
    pub deleted_at: i64,
    pub metadata: sakka_content::content::source_envelope::PostEditableMetadata,
}
/// List deleted documents visible under the actor's current write and owner policy.
pub async fn list_retained_documents(
    pool: &Pool,
    actor: &DocumentReader,
) -> Result<Vec<RetainedDocumentSummary>, DocumentError> {
    let mut tx = pool.begin().await?;
    let sql = format!(
        "SELECT {JOINED_HEAD_COLUMNS},{} \
         FROM post_document_heads h {} \
         JOIN spaces s ON s.slug=h.space \
         JOIN space_permissions p ON p.space_slug=h.space AND p.user_id=$1 \
         JOIN users u ON u.id=$2 \
         WHERE h.deleted_at IS NOT NULL AND s.space_type='blog' \
         AND p.role IN ('author','editor','space-admin') AND (h.owner_id=$3 OR u.role='admin') \
         ORDER BY h.deleted_at DESC,h.post_id",
        catalog::METADATA_COLUMNS,
        catalog::METADATA_JOINS,
    );
    let rows: Vec<crate::Row> = sqlx::query(sq(&sql))
        .bind(actor.user_id)
        .bind(actor.user_id)
        .bind(actor.user_id)
        .fetch_all(&mut *tx)
        .await?;
    let mut result = Vec::with_capacity(rows.len());
    for row in rows {
        let head = Head::from_row(&row)?;
        let metadata = catalog::metadata_from_row(&row, &head.post_id, head.draft_revision)?;
        result.push(RetainedDocumentSummary {
            post_id: head.post_id.clone(),
            location: head.location(),
            revision: head.draft_revision.to_string(),
            deleted_at: head.deleted_at.expect("query selects deleted heads only"),
            metadata,
        });
    }
    tx.commit().await?;
    Ok(result)
}
/// Return a bounded location page under current membership and owner policy.
pub async fn list_documents(
    pool: &Pool,
    actor: &DocumentReader,
    space: &str,
    after: Option<&str>,
    limit: u32,
) -> Result<Vec<PostDocumentSummary>, DocumentError> {
    page_limit(limit)?;
    if let Some(id) = after {
        valid_id(id)?;
    }
    let location = PostLocation {
        space: space.into(),
        category: "_".into(),
        slug: "_".into(),
    };
    valid_stored_location(&location)?;
    let mut tx = pool.begin().await?;
    authorize(&mut tx, actor.user_id, &location, None).await?;
    let sql = format!(
        "SELECT {HEAD_COLUMNS} FROM post_document_heads WHERE space=$1 AND deleted_at IS NULL AND post_id>$2 AND (owner_id=$3 OR EXISTS(SELECT 1 FROM users WHERE id=$4 AND role='admin')) ORDER BY post_id LIMIT $5"
    );
    let rows: Vec<Head> = sqlx::query_as(sq(&sql))
        .bind(space)
        .bind(after.unwrap_or(""))
        .bind(actor.user_id)
        .bind(actor.user_id)
        .bind(i64::from(limit))
        .fetch_all(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(rows
        .into_iter()
        .map(|h| PostDocumentSummary {
            location: h.location(),
            post_id: h.post_id,
            draft_revision: h.draft_revision.to_string(),
            published_revision: h.published_revision.map(|v| v.to_string()),
        })
        .collect())
}
/// Read revision metadata without loading the potentially large retained source.
pub async fn revision_metadata(
    pool: &Pool,
    actor: &DocumentReader,
    post: &str,
    after: Option<&str>,
    limit: u32,
) -> Result<Vec<RevisionSummary>, DocumentError> {
    page_limit(limit)?;
    valid_id(post)?;
    let after = after.map(revision).transpose()?.unwrap_or(0);
    let mut tx = pool.begin().await?;
    let head = load_retained_head(&mut tx, post).await?;
    authorize(
        &mut tx,
        actor.user_id,
        &head.location(),
        Some(head.owner_id),
    )
    .await?;
    let rows:Vec<(i64,String,String,String,String,i64,i64)>=sqlx::query_as(sq("SELECT revision,space,category,slug,source_hash,created_by,created_at FROM post_document_revisions WHERE post_id=$1 AND revision>$2 ORDER BY revision LIMIT $3"))
        .bind(post).bind(after).bind(i64::from(limit)).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    Ok(rows
        .into_iter()
        .map(
            |(revision, space, category, slug, source_hash, created_by, created_at)| {
                RevisionSummary {
                    revision: revision.to_string(),
                    location: PostLocation {
                        space,
                        category,
                        slug,
                    },
                    source_hash,
                    created_by,
                    created_at,
                }
            },
        )
        .collect())
}
/// Return newest retained revision metadata first. `before` is an exclusive
/// canonical revision cursor, so older pages never repeat the previous row.
pub async fn revision_metadata_newest(
    pool: &Pool,
    actor: &DocumentReader,
    post: &str,
    before: Option<&str>,
    limit: u32,
) -> Result<Vec<RevisionSummary>, DocumentError> {
    page_limit(limit)?;
    valid_id(post)?;
    let before = before.map(revision).transpose()?;
    let mut tx = pool.begin().await?;
    let head = load_retained_head(&mut tx, post).await?;
    authorize(
        &mut tx,
        actor.user_id,
        &head.location(),
        Some(head.owner_id),
    )
    .await?;
    let rows: Vec<(i64, String, String, String, String, i64, i64)> = if let Some(before) = before {
        sqlx::query_as(sq(
            "SELECT revision,space,category,slug,source_hash,created_by,created_at \
                 FROM post_document_revisions WHERE post_id=$1 AND revision<$2 \
                 ORDER BY revision DESC LIMIT $3",
        ))
        .bind(post)
        .bind(before)
        .bind(i64::from(limit))
        .fetch_all(&mut *tx)
        .await?
    } else {
        sqlx::query_as(sq(
            "SELECT revision,space,category,slug,source_hash,created_by,created_at \
                 FROM post_document_revisions WHERE post_id=$1 \
                 ORDER BY revision DESC LIMIT $2",
        ))
        .bind(post)
        .bind(i64::from(limit))
        .fetch_all(&mut *tx)
        .await?
    };
    tx.commit().await?;
    Ok(rows
        .into_iter()
        .map(
            |(revision, space, category, slug, source_hash, created_by, created_at)| {
                RevisionSummary {
                    revision: revision.to_string(),
                    location: PostLocation {
                        space,
                        category,
                        slug,
                    },
                    source_hash,
                    created_by,
                    created_at,
                }
            },
        )
        .collect())
}
/// Load one exact retained source after authorizing its current owning document.
pub async fn get_revision(
    pool: &Pool,
    actor: &DocumentReader,
    post: &str,
    saved: &str,
) -> Result<RevisionRecord, DocumentError> {
    valid_id(post)?;
    let saved = revision(saved)?;
    let mut tx = pool.begin().await?;
    let head = load_retained_head(&mut tx, post).await?;
    authorize(
        &mut tx,
        actor.user_id,
        &head.location(),
        Some(head.owner_id),
    )
    .await?;
    let row:StoredRevision=sqlx::query_as(sq("SELECT revision,space,category,slug,raw_post,source_hash,created_by,created_at FROM post_document_revisions WHERE post_id=$1 AND revision=$2"))
        .bind(post).bind(saved).fetch_optional(&mut *tx).await?.ok_or(DocumentError::Missing)?;
    if hash(row.raw_post.as_bytes()) != row.source_hash {
        return Err(DocumentError::Storage(anyhow::anyhow!(
            "Stored source hash mismatch"
        )));
    }
    tx.commit().await?;
    Ok(row.into_record())
}
fn page_limit(limit: u32) -> Result<(), DocumentError> {
    if (1..=50).contains(&limit) {
        Ok(())
    } else {
        Err(DocumentError::Invalid("Invalid page size".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{cleanup, pool};
    #[tokio::test]
    async fn document_query_pages_keep_source_out_and_require_current_owner_access() {
        let p = pool().await;
        sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
            .execute(&p)
            .await
            .unwrap();
        let a = crate::test_support::writer(
            &p,
            crate::users::create(&p, "reader-owner", "fake", crate::users::Role::User)
                .await
                .unwrap(),
        )
        .await;
        let b = crate::test_support::writer(
            &p,
            crate::users::create(&p, "other-author", "fake", crate::users::Role::User)
                .await
                .unwrap(),
        )
        .await;
        for uid in [a.user_id, b.user_id] {
            crate::permissions::set(&p, uid, "news", "author")
                .await
                .unwrap();
        }
        let raw = "---\ntitle = \"Private title\"\ndate = \"2026-10-27\"\n---\nSECRET".to_string();
        let d = SourceEnvelope::parse(raw.clone()).unwrap().draft();
        let first = create_document(
            &p,
            a.grant(),
            CreateDocumentRequest {
                mode: crate::post_documents::SaveMode {
                    kind: crate::post_documents::SaveKind::Explicit,
                    edit_session: None,
                },
                space: "news".into(),
                request_id: uuid::Uuid::new_v4().to_string(),
                draft_session_id: uuid::Uuid::new_v4().to_string(),
                category: "articles".into(),
                slug: Some("private".into()),
                title_slug: None,
                document: d,
            },
        )
        .await
        .unwrap();
        let rows = list_documents(&p, &a.reader(), "news", None, 50)
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].post_id, first.post_id);
        assert!(
            list_documents(&p, &b.reader(), "news", None, 50)
                .await
                .unwrap()
                .is_empty()
        );
        let metadata = revision_metadata(&p, &a.reader(), &first.post_id, None, 50)
            .await
            .unwrap();
        assert_eq!(metadata.len(), 1);
        let json = serde_json::to_string(&metadata).unwrap();
        assert!(!json.contains("SECRET") && !json.contains("Private title"));
        assert_eq!(
            get_revision(&p, &a.reader(), &first.post_id, "1")
                .await
                .unwrap()
                .raw_post,
            raw
        );
        assert!(matches!(
            get_revision(&p, &b.reader(), &first.post_id, "1").await,
            Err(DocumentError::Denied)
        ));
        assert!(matches!(
            list_documents(&p, &a.reader(), "news", None, 51).await,
            Err(DocumentError::Invalid(_))
        ));
        crate::permissions::set(&p, a.user_id, "news", "reader")
            .await
            .unwrap();
        assert!(matches!(
            revision_metadata(&p, &a.reader(), &first.post_id, None, 50).await,
            Err(DocumentError::Denied)
        ));
        cleanup(p).await;
    }
}
