//! Protected address resolution for exact legacy source downloads.
//! The legacy address lock remains held until the caller finishes reading its file.
use super::*;

pub enum SourceSelection {
    Saved(Vec<u8>),
    Legacy(LegacySourceGuard),
}

/// Keeps the legacy address mutation queue locked through the caller's filesystem read.
pub struct LegacySourceGuard {
    tx: crate::WriteTransaction,
}

impl LegacySourceGuard {
    pub async fn finish(self) -> Result<(), DocumentError> {
        self.tx.commit().await?;
        Ok(())
    }
}

/// Resolve the current address and authorize before any filesystem inspection.
/// A managed address always returns its canonical saved revision, never a mirror
/// or externally observed proposal.
pub async fn select_source(
    pool: &Pool,
    actor: &DocumentReader,
    location: &PostLocation,
) -> Result<SourceSelection, DocumentError> {
    valid_location(location)?;
    let mut tx = begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    authorize(&mut tx, actor.user_id, location, None).await?;

    // An active managed head owns the address even if a legacy mirror remains.
    if let Some(post) = find_id(&mut tx, location).await? {
        let head = load_head(&mut tx, &post, false).await?;
        authorize(
            &mut tx,
            actor.user_id,
            &head.location(),
            Some(head.owner_id),
        )
        .await?;
        let bytes = saved_bytes(&mut tx, &head).await?;
        tx.commit().await?;
        return Ok(SourceSelection::Saved(bytes));
    }

    // A retained external alias still belongs to the managed identity. Its
    // observed raw source is not an authorized saved revision.
    let alias: Option<String> = sqlx::query_scalar(sq(
        "SELECT post_id FROM post_document_external_aliases WHERE space=$1 AND category=$2 AND slug=$3",
    ))
    .bind(&location.space)
    .bind(&location.category)
    .bind(&location.slug)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(post) = alias {
        let head = load_retained_head(&mut tx, &post, false).await?;
        authorize(
            &mut tx,
            actor.user_id,
            &head.location(),
            Some(head.owner_id),
        )
        .await?;
        let bytes = saved_bytes(&mut tx, &head).await?;
        tx.commit().await?;
        return Ok(SourceSelection::Saved(bytes));
    }

    let row: Option<(Option<i64>,)> = sqlx::query_as(sq(
        "SELECT author_id FROM posts WHERE space=$1 AND category=$2 AND slug=$3",
    ))
    .bind(&location.space)
    .bind(&location.category)
    .bind(&location.slug)
    .fetch_optional(&mut **tx)
    .await?;
    // Case-insensitive storage hosts can resolve a differently cased URL to
    // the same file. Preserve the managed identity instead of reading a mirror.
    let category_key = sakka_content::navigation::routes::portable_key(&location.category);
    let slug_key = sakka_content::navigation::routes::portable_key(&location.slug);
    let aliases: Vec<(String, String, String)> = sqlx::query_as(sq(
        "SELECT post_id,category,slug FROM post_document_external_aliases WHERE space=$1",
    ))
    .bind(&location.space)
    .fetch_all(&mut **tx)
    .await?;
    if let Some((post, _, _)) = aliases.into_iter().find(|(_, category, slug)| {
        sakka_content::navigation::routes::portable_key(category) == category_key
            && sakka_content::navigation::routes::portable_key(slug) == slug_key
    }) {
        let head = load_retained_head(&mut tx, &post, false).await?;
        authorize(
            &mut tx,
            actor.user_id,
            &head.location(),
            Some(head.owner_id),
        )
        .await?;
        let bytes = saved_bytes(&mut tx, &head).await?;
        tx.commit().await?;
        return Ok(SourceSelection::Saved(bytes));
    }
    if let Some(post) = crate::posts::managed_at_in(
        &mut **tx,
        &location.space,
        &location.category,
        &location.slug,
    )
    .await?
    {
        let head = load_retained_head(&mut tx, &post, false).await?;
        // A deleted identity's exact old address can be reused by a new
        // indexed legacy post; that row's current owner wins.
        let exact_reuse =
            head.deleted_at.is_some() && head.location() == *location && row.is_some();
        if !exact_reuse {
            authorize(
                &mut tx,
                actor.user_id,
                &head.location(),
                Some(head.owner_id),
            )
            .await?;
            let bytes = saved_bytes(&mut tx, &head).await?;
            tx.commit().await?;
            return Ok(SourceSelection::Saved(bytes));
        }
    }
    if let Some((owner,)) = row {
        authorize(&mut tx, actor.user_id, location, Some(owner)).await?;
        return Ok(SourceSelection::Legacy(LegacySourceGuard { tx }));
    }

    // Retained head at its last location is canonical only while that address
    // has not been reused by an indexed legacy post.
    let retained: Option<String> = sqlx::query_scalar(sq(
        "SELECT post_id FROM post_document_heads WHERE space=$1 AND category=$2 AND slug=$3 AND deleted_at IS NOT NULL ORDER BY deleted_at DESC,post_id LIMIT 1",
    ))
    .bind(&location.space)
    .bind(&location.category)
    .bind(&location.slug)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(post) = retained {
        let head = load_retained_head(&mut tx, &post, false).await?;
        authorize(
            &mut tx,
            actor.user_id,
            &head.location(),
            Some(head.owner_id),
        )
        .await?;
        let bytes = saved_bytes(&mut tx, &head).await?;
        tx.commit().await?;
        return Ok(SourceSelection::Saved(bytes));
    }

    // An unindexed source has no trustworthy owner. Only a global admin with
    // explicit write membership in this blog space may inspect its filesystem.
    authorize(&mut tx, actor.user_id, location, Some(None)).await?;
    Ok(SourceSelection::Legacy(LegacySourceGuard { tx }))
}

async fn saved_bytes(tx: &mut storage::Tx, head: &Head) -> Result<Vec<u8>, DocumentError> {
    let row: Option<(String, String)> = sqlx::query_as(sq(
        "SELECT raw_post,source_hash FROM post_document_revisions WHERE post_id=$1 AND revision=$2",
    ))
    .bind(&head.post_id)
    .bind(head.draft_revision)
    .fetch_optional(&mut **tx)
    .await?;
    let (raw, stored_hash) = row.ok_or(DocumentError::Missing)?;
    if raw.len() > 8 * 1024 * 1024 {
        return Err(DocumentError::Limit);
    }
    if hash(raw.as_bytes()) != stored_hash {
        return Err(DocumentError::Storage(anyhow::anyhow!(
            "Stored source hash mismatch"
        )));
    }
    Ok(raw.into_bytes())
}

#[cfg(test)]
mod tests;
