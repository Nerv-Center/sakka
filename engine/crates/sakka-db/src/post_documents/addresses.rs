//! Picks the next free address for a post whose address follows its title.
//! Draft rows move atomically with their heads; published posts never follow titles.
use crate::post_documents::storage::{Head, Tx, valid_location, write_error};
use crate::post_documents::{DocumentError, PostLocation};
use crate::{posts, sq};
use sakka_content::content::source_envelope::SourceEnvelope;
use sakka_content::navigation::routes::portable_key;

pub const MAX_ADDRESS_SUFFIX: u32 = 100;

pub(crate) async fn free_address_in(
    tx: &mut Tx,
    space: &str,
    category: &str,
    base: &str,
    owner: Option<&str>,
) -> Result<String, DocumentError> {
    let mut location = PostLocation {
        space: space.to_owned(),
        category: category.to_owned(),
        slug: base.to_owned(),
    };
    let base_validation = valid_location(&location);
    let mut any_valid_candidate = false;
    for suffix in 1..=MAX_ADDRESS_SUFFIX {
        location.slug = if suffix == 1 {
            base.to_owned()
        } else {
            format!("{base}-{suffix}")
        };
        if valid_location(&location).is_err() {
            continue;
        }
        any_valid_candidate = true;
        crate::post_documents::mutations::lock_key(
            tx,
            &format!("document-location:{space}/{category}/{}", location.slug),
        )
        .await?;
        let managed = posts::managed_at_in(tx, space, category, &location.slug).await?;
        let indexed: bool = sqlx::query_scalar(sq(
            "SELECT EXISTS(SELECT 1 FROM posts WHERE space=$1 AND category=$2 AND slug=$3)",
        ))
        .bind(space)
        .bind(category)
        .bind(&location.slug)
        .fetch_one(&mut **tx)
        .await?;
        if (!indexed && managed.is_none()) || (owner.is_some() && managed.as_deref() == owner) {
            return Ok(location.slug);
        }
    }
    if !any_valid_candidate {
        base_validation?;
    }
    Err(DocumentError::Limit)
}

fn draft_row(head: &Head, envelope: &SourceEnvelope) -> Result<posts::PostRow, DocumentError> {
    let (fm, _) = sakka_content::content::frontmatter::parse_frontmatter(envelope.raw())
        .map_err(|error| DocumentError::Storage(error.into()))?;
    let mut row = posts::row_from_fm(
        &head.space,
        &head.category,
        &head.slug,
        &fm,
        std::path::Path::new(""),
        head.owner_id,
    );
    row.draft = true;
    Ok(row)
}

pub(crate) async fn index_draft_in(
    tx: &mut Tx,
    head: &Head,
    envelope: &SourceEnvelope,
) -> Result<(), DocumentError> {
    if head.live_version.is_none() {
        // A frozen legacy baseline is already published, even before version backfill.
        let baseline: bool = sqlx::query_scalar(sq(
            "SELECT legacy_baseline_revision IS NOT NULL FROM post_document_heads WHERE post_id=$1",
        ))
        .bind(&head.post_id)
        .fetch_one(&mut **tx)
        .await?;
        if baseline {
            return Ok(());
        }
        posts::upsert_index_in(tx, &draft_row(head, envelope)?)
            .await
            .map_err(DocumentError::Storage)?;
    }
    Ok(())
}

pub(super) async fn follow_title_in(
    tx: &mut Tx,
    head: &mut Head,
    envelope: &SourceEnvelope,
    title_slug: Option<&str>,
) -> Result<(), DocumentError> {
    let Some(base) =
        title_slug.filter(|_| head.address_follows_title && head.live_version.is_none())
    else {
        return Ok(());
    };
    if head.slug == base || (2..=MAX_ADDRESS_SUFFIX).any(|n| head.slug == format!("{base}-{n}")) {
        return Ok(());
    }
    let old = head.location();
    let slug =
        match free_address_in(tx, &head.space, &head.category, base, Some(&head.post_id)).await {
            Ok(slug) => slug,
            Err(error) if !error.is_database_failure() => return Ok(()),
            Err(error) => return Err(error),
        };
    let location = PostLocation {
        slug,
        ..old.clone()
    };
    if let Err(error) =
        crate::publications::posts::assert_route_available(tx, &location, Some(&head.post_id)).await
    {
        return if error.is_database_failure() {
            Err(error)
        } else {
            Ok(())
        };
    }
    head.slug = location.slug;
    sqlx::query(sq(
        "UPDATE post_document_heads SET slug=$1,category_key=$2,slug_key=$3 WHERE post_id=$4",
    ))
    .bind(&head.slug)
    .bind(portable_key(&head.category))
    .bind(portable_key(&head.slug))
    .bind(&head.post_id)
    .execute(&mut **tx)
    .await
    .map_err(write_error)?;
    posts::relocate_row_in(
        tx,
        &old.space,
        &old.category,
        &old.slug,
        &draft_row(head, envelope)?,
    )
    .await
    .map_err(DocumentError::Storage)?;
    sqlx::query(sq("UPDATE post_route_reservations SET slug=$1,category_key=$2,slug_key=$3 WHERE post_id=$4 AND space=$5 AND category=$6 AND slug=$7"))
        .bind(&head.slug).bind(portable_key(&head.category)).bind(portable_key(&head.slug)).bind(&head.post_id)
        .bind(&old.space).bind(&old.category).bind(&old.slug).execute(&mut **tx).await.map_err(write_error)?;
    Ok(())
}
