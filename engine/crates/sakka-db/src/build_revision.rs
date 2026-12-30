//! Public-content revision guards for generation activation. Private section
//! drafts do not invalidate an accepted build; committed public changes do.
use crate::{Db, Pool, content_references};

pub async fn read(pool: &Pool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT revision FROM public_build_state WHERE id=1")
        .fetch_one(pool)
        .await
}

/// Public output is safe only after a generation containing the latest
/// privacy change has activated. Read the shared row on every public request.
pub async fn public_pages_ready(pool: &Pool) -> Result<bool, sqlx::Error> {
    let (privacy, published): (i64, i64) = sqlx::query_as(
        "SELECT privacy_revision, published_revision FROM public_build_state WHERE id=1",
    )
    .fetch_one(pool)
    .await?;
    Ok(published >= privacy)
}

/// The public revision and the publication queue's admission clock. Every
/// committed change to public content moves the revision, through the
/// public tables' triggers, and every queued publication moves the clock. A
/// transaction that rolled back moves neither.
pub async fn change_counters(pool: &Pool) -> Result<(i64, i64), sqlx::Error> {
    sqlx::query_as(
        "SELECT b.revision, q.last_created_at FROM public_build_state b \
         CROSS JOIN publication_queue_state q WHERE b.id=1 AND q.id=1",
    )
    .fetch_one(pool)
    .await
}

/// Mark an already-indexed loss of public readability in its write transaction.
pub async fn mark_privacy_change_in(tx: &mut sqlx::Transaction<'_, Db>) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE public_build_state SET privacy_revision=revision WHERE id=1")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Open the gate only for the revision protected by the build's activation guard.
pub async fn mark_published_in(
    tx: &mut sqlx::Transaction<'_, Db>,
    revision: i64,
) -> Result<(), sqlx::Error> {
    let changed = sqlx::query(crate::sq(
        "UPDATE public_build_state SET published_revision=$1 WHERE id=1 AND revision=$2",
    ))
    .bind(revision)
    .bind(revision)
    .execute(&mut **tx)
    .await?;
    if changed.rows_affected() == 1 {
        Ok(())
    } else {
        Err(sqlx::Error::RowNotFound)
    }
}

#[derive(Debug)]
pub struct PublicInputChanged;

impl std::fmt::Display for PublicInputChanged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "Public content changed during this build. Rebuild to publish the current content.",
        )
    }
}

impl std::error::Error for PublicInputChanged {}

pub async fn guard(pool: &Pool, expected: i64) -> anyhow::Result<sqlx::Transaction<'_, Db>> {
    let mut tx = content_references::begin_write(pool).await?;
    let actual:Option<i64>=sqlx::query_scalar(crate::sq("UPDATE public_build_state SET revision=revision WHERE id=1 AND revision=$1 RETURNING revision"))
        .bind(expected).fetch_optional(&mut *tx).await?;
    if actual != Some(expected) {
        return Err(anyhow::Error::new(PublicInputChanged));
    }
    Ok(tx)
}

pub fn public_input_changed(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| cause.is::<PublicInputChanged>())
}

#[cfg(test)]
mod addition_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{cleanup, pool, seed, space_write};

    #[tokio::test]
    async fn a_changed_revision_is_reported_as_public_input_changed() {
        let pool = pool().await;
        let actual = read(&pool).await.unwrap();
        let error = guard(&pool, actual - 1).await.unwrap_err();
        assert!(public_input_changed(&error));
        assert_eq!(
            error.to_string(),
            "Public content changed during this build. Rebuild to publish the current content."
        );
        assert!(public_input_changed(&error.context("outer")));
        assert!(!public_input_changed(&anyhow::anyhow!("other")));
        cleanup(pool).await;
    }

    #[tokio::test]
    async fn privacy_change_requires_a_matching_published_revision() {
        let pool = pool().await;
        seed(&pool).await;
        assert!(!public_pages_ready(&pool).await.unwrap());

        let first_revision = read(&pool).await.unwrap();
        let mut first_build = guard(&pool, first_revision).await.unwrap();
        mark_published_in(&mut first_build, first_revision)
            .await
            .unwrap();
        first_build.commit().await.unwrap();
        assert!(public_pages_ready(&pool).await.unwrap());

        let mut rolled_back = content_references::begin_write(&pool).await.unwrap();
        sqlx::query("UPDATE spaces SET name='Uncommitted' WHERE slug='game'")
            .execute(&mut *rolled_back)
            .await
            .unwrap();
        mark_privacy_change_in(&mut rolled_back).await.unwrap();
        rolled_back.rollback().await.unwrap();
        assert!(public_pages_ready(&pool).await.unwrap());

        let mut changed = content_references::begin_write(&pool).await.unwrap();
        sqlx::query("UPDATE spaces SET name='Private' WHERE slug='game'")
            .execute(&mut *changed)
            .await
            .unwrap();
        mark_privacy_change_in(&mut changed).await.unwrap();
        changed.commit().await.unwrap();
        assert!(!public_pages_ready(&pool).await.unwrap());
        assert!(guard(&pool, first_revision).await.is_err());

        let current_revision = read(&pool).await.unwrap();
        let mut current_build = guard(&pool, current_revision).await.unwrap();
        mark_published_in(&mut current_build, current_revision)
            .await
            .unwrap();
        current_build.commit().await.unwrap();
        assert!(public_pages_ready(&pool).await.unwrap());
        cleanup(pool).await;
    }

    #[tokio::test]
    async fn public_edits_reject_stale_activation_but_private_drafts_do_not() {
        let pool = pool().await;
        seed(&pool).await;
        let before = read(&pool).await.unwrap();
        let draft = sakka_content::space_page::SpacePageDraft::blank("Cast", "cast");
        let page = space_write(&pool, "game")
            .await
            .create_space_page(&draft)
            .await
            .unwrap();
        space_write(&pool, "game")
            .await
            .save_space_page(page.key.as_str(), &draft, 1)
            .await
            .unwrap();
        space_write(&pool, "game")
            .await
            .save_portal(
                &sakka_content::space_portal::SpacePortalDraft {
                    document: Default::default(),
                },
                0,
            )
            .await
            .unwrap();
        space_write(&pool, "game")
            .await
            .save_navigation(&Default::default(), 0)
            .await
            .unwrap();
        let global = sakka_content::page_document::PageDraft {
            title: "Draft".into(),
            document: Default::default(),
            in_nav: false,
            nav_order: 0,
        };
        crate::page_drafts::create(&pool, "draft", &global, "blank-sections")
            .await
            .unwrap();
        crate::page_drafts::save_state(&pool, "draft", &global, 0)
            .await
            .unwrap();
        assert_eq!(read(&pool).await.unwrap(), before);
        guard(&pool, before)
            .await
            .unwrap()
            .rollback()
            .await
            .unwrap();
        sqlx::query("UPDATE spaces SET name='Changed' WHERE slug='game'")
            .execute(&pool)
            .await
            .unwrap();
        assert!(guard(&pool, before).await.is_err());
        let current = read(&pool).await.unwrap();
        sqlx::query("UPDATE space_pages SET published_json=draft_json,published_revision=revision")
            .execute(&pool)
            .await
            .unwrap();
        assert!(read(&pool).await.unwrap() > current);
        cleanup(pool).await;
    }
}
