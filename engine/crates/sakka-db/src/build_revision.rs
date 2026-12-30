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

/// Which committed changes may follow a captured build input.
#[derive(Clone, Copy, Debug)]
pub enum Policy {
    /// Require the same revision and addition count at activation.
    Exact,
    /// Permit later revisions proved to contain only new public file posts.
    AllowAdditions,
}

#[derive(Clone, Copy, Debug, sqlx::FromRow)]
struct State {
    revision: i64,
    public_post_additions: i64,
    privacy_revision: i64,
    published_revision: i64,
}

impl State {
    async fn read(pool: &Pool) -> Result<Self, sqlx::Error> {
        sqlx::query_as(
            "SELECT revision, public_post_additions, privacy_revision, published_revision \
             FROM public_build_state WHERE id=1",
        )
        .fetch_one(pool)
        .await
    }

    fn validate(self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.revision >= 0
                && (0..=self.revision).contains(&self.public_post_additions)
                && (0..=self.revision).contains(&self.privacy_revision)
                // The publication gate stores -1 until the first activation.
                && (-1..=self.revision).contains(&self.published_revision),
            "Invalid public build revision state"
        );
        Ok(())
    }
}

/// Input revision and addition count read together before loading public inputs.
#[derive(Clone, Copy, Debug)]
pub struct Capture {
    state: State,
    policy: Policy,
}

impl Capture {
    /// Require unchanged inputs when later checking this same capture.
    pub fn strict(self) -> Self {
        Self {
            policy: Policy::Exact,
            ..self
        }
    }

    fn check(self, actual: State) -> anyhow::Result<()> {
        actual.validate()?;
        let captured = self.state;
        if !(captured.privacy_revision..=captured.revision).contains(&actual.privacy_revision)
            || !(captured.published_revision..=captured.revision)
                .contains(&actual.published_revision)
        {
            return Err(PublicInputChanged.into());
        }

        let revisions = actual.revision.checked_sub(captured.revision);
        let additions = actual
            .public_post_additions
            .checked_sub(captured.public_post_additions);
        match (self.policy, revisions, additions) {
            (_, Some(0), Some(0)) => Ok(()),
            (Policy::AllowAdditions, Some(revisions), Some(additions))
                if revisions > 0 && revisions == additions =>
            {
                Ok(())
            }
            _ => Err(PublicInputChanged.into()),
        }
    }
}

/// Capture the counters in one database read before starting a build attempt.
pub async fn capture(pool: &Pool, policy: Policy) -> anyhow::Result<Capture> {
    let state = State::read(pool).await?;
    state.validate()?;
    Ok(Capture { state, policy })
}

/// Check whether rendering may continue. Activation still requires a write guard.
pub async fn check_capture(pool: &Pool, capture: Capture) -> anyhow::Result<()> {
    capture.check(State::read(pool).await?)
}

/// Revision proof obtained by locking the public state in the activation transaction.
#[derive(Debug)]
pub struct LockedCapture {
    revision: i64,
    actual: State,
}

impl LockedCapture {
    /// Whether successful activation leaves new public posts for a later build.
    pub fn needs_follow_up(&self) -> bool {
        self.actual.revision > self.revision
    }
}

/// Lock the content write queue and public revision row before checking activation.
pub async fn guard_capture(
    pool: &Pool,
    capture: Capture,
) -> anyhow::Result<(sqlx::Transaction<'_, Db>, LockedCapture)> {
    let mut tx = content_references::begin_write(pool).await?;
    let actual = sqlx::query_as(
        "UPDATE public_build_state SET revision=revision WHERE id=1 \
         RETURNING revision, public_post_additions, privacy_revision, published_revision",
    )
    .fetch_one(&mut *tx)
    .await?;
    capture.check(actual)?;
    let locked = LockedCapture {
        revision: capture.state.revision,
        actual,
    };
    Ok((tx, locked))
}

/// Record the captured revision in the same transaction that locked the proof.
pub async fn mark_captured_in(
    tx: &mut sqlx::Transaction<'_, Db>,
    locked: LockedCapture,
) -> Result<(), sqlx::Error> {
    let changed = sqlx::query(crate::sq(
        "UPDATE public_build_state SET published_revision=$1 \
         WHERE id=1 AND revision=$2 AND public_post_additions=$3 \
           AND privacy_revision BETWEEN $4 AND $1 AND published_revision BETWEEN $5 AND $1",
    ))
    .bind(locked.revision)
    .bind(locked.actual.revision)
    .bind(locked.actual.public_post_additions)
    .bind(locked.actual.privacy_revision)
    .bind(locked.actual.published_revision)
    .execute(&mut **tx)
    .await?;
    if changed.rows_affected() == 1 {
        Ok(())
    } else {
        Err(sqlx::Error::RowNotFound)
    }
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
