//! One bounded step of a background category delete, run under the caller's
//! write transaction and filesystem operation.

use super::scan::{check_destinations, ensure_general_in, observe_post, take_post_files};
use crate::api::categories::ApiError;
use crate::api::mutation::Operation;
use crate::serve::AppState;
use sakka_db::category_deletions::{self, phase, reason};
use sakka_db::post_documents::{DocumentError, PostLocation};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BatchLimits {
    pub(crate) posts: usize,
    pub(crate) journal_bytes: u64,
    pub(crate) records: i64,
    pub(crate) time: Duration,
}

impl BatchLimits {
    pub(crate) const DEFAULT: Self = Self {
        posts: 500,
        journal_bytes: 2 * 1024 * 1024,
        records: 500,
        time: Duration::from_millis(500),
    };
}

/// The most journal metadata one post of a batch can append. A post's file
/// is moved from `from` to `to`, or removed when the post was withdrawn;
/// which one is decided later, so the batch reserves room for either.
pub(crate) fn post_journal_bound(from: &str, to: &str) -> u64 {
    crate::mutation_store::move_metadata_bound(from, to)
        .max(crate::mutation_store::remove_metadata_bound(from))
}

#[cfg(test)]
static TEST_LIMITS: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, BatchLimits>>,
> = std::sync::OnceLock::new();

pub(crate) fn limits(project: &Path) -> BatchLimits {
    #[cfg(not(test))]
    let _ = project;
    #[cfg(test)]
    if let Some(value) = TEST_LIMITS
        .get()
        .and_then(|values| values.lock().unwrap().get(project).copied())
    {
        return value;
    }
    BatchLimits::DEFAULT
}

#[cfg(test)]
pub(crate) fn set_test_limits(project: &Path, limits: BatchLimits) {
    TEST_LIMITS
        .get_or_init(Default::default)
        .lock()
        .unwrap()
        .insert(project.to_owned(), limits);
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TestExit {
    AfterMoves,
    AfterCommit,
}

#[cfg(test)]
static TEST_EXIT: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, (i64, TestExit, bool)>>,
> = std::sync::OnceLock::new();

#[cfg(test)]
pub(crate) fn set_test_exit(project: &Path, moved_at_least: i64, when: TestExit) {
    TEST_EXIT
        .get_or_init(Default::default)
        .lock()
        .unwrap()
        .insert(project.to_owned(), (moved_at_least, when, false));
}

#[cfg(test)]
pub(crate) fn test_exit_due(project: &Path) -> bool {
    TEST_EXIT
        .get()
        .and_then(|values| values.lock().unwrap().get(project).map(|value| value.2))
        .unwrap_or(false)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StopReason {
    Publishing,
    AddressInUse(String),
    TrashAddressInUse(String),
    CrossSpace(String),
    UnmatchedFile(String),
    NotAPost,
    TargetMissing(String),
}

impl StopReason {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::Publishing => reason::PUBLISHING,
            Self::AddressInUse(_) | Self::TrashAddressInUse(_) => reason::ADDRESS_IN_USE,
            Self::CrossSpace(_) => reason::CROSS_SPACE,
            Self::UnmatchedFile(_) => reason::UNMATCHED_FILE,
            Self::NotAPost => reason::NOT_A_POST,
            Self::TargetMissing(_) => reason::TARGET_MISSING,
        }
    }

    pub(crate) fn detail(&self) -> Option<&str> {
        match self {
            Self::AddressInUse(slug)
            | Self::TrashAddressInUse(slug)
            | Self::CrossSpace(slug)
            | Self::UnmatchedFile(slug)
            | Self::TargetMissing(slug) => Some(slug),
            Self::Publishing | Self::NotAPost => None,
        }
    }

    pub(crate) fn request_error(&self) -> ApiError {
        match self {
            Self::Publishing => ApiError::conflict(
                "A post in this category is being published. Try again in a moment.",
            ),
            Self::AddressInUse(slug) => {
                ApiError::conflict(format!("Post '{slug}' already exists in target category"))
            }
            Self::TrashAddressInUse(_) => ApiError::conflict(
                "A post in Trash has the same address as a post in general. Delete it permanently from Trash first.",
            ),
            Self::CrossSpace(slug) => {
                ApiError::conflict(format!("Post '{slug}' cannot move to another space"))
            }
            Self::UnmatchedFile(slug) => ApiError::conflict(format!(
                "Move or remove '{slug}.typ' before deleting this category"
            )),
            Self::NotAPost => {
                ApiError::conflict("Move non-post files out of the category before deleting it")
            }
            Self::TargetMissing(_) => ApiError::not_found("Target category not found"),
        }
    }
}

#[derive(Debug)]
pub(crate) enum StepError {
    Stop(StopReason),
    Fault(ApiError),
}

impl From<ApiError> for StepError {
    fn from(error: ApiError) -> Self {
        Self::Fault(error)
    }
}

impl From<sqlx::Error> for StepError {
    fn from(error: sqlx::Error) -> Self {
        Self::Fault(ApiError::from(error))
    }
}

impl From<anyhow::Error> for StepError {
    fn from(error: anyhow::Error) -> Self {
        Self::Fault(ApiError::from(error))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum StepDone {
    Continue,
    Finished {
        moved_to_general: i64,
        moved_to_target: i64,
    },
}

pub(crate) fn find_conflict(
    files: &[String],
    fileless: &[String],
    selected: &HashSet<String>,
    cross_space: bool,
    holds: impl Fn(&str) -> bool,
    active_here: impl Fn(&str) -> bool,
) -> Option<StopReason> {
    for slug in files {
        if holds(slug) && !active_here(slug) {
            return Some(StopReason::UnmatchedFile(slug.clone()));
        }
        if holds(slug) && selected.contains(slug) && cross_space {
            return Some(StopReason::CrossSpace(slug.clone()));
        }
    }
    for slug in fileless {
        if selected.contains(slug) && cross_space {
            return Some(StopReason::CrossSpace(slug.clone()));
        }
    }
    None
}

fn relocate_error(error: anyhow::Error, slug: &str) -> StepError {
    match error.downcast::<DocumentError>() {
        Ok(DocumentError::PublishingInProgress) => StepError::Stop(StopReason::Publishing),
        Ok(DocumentError::AddressInUse) => {
            StepError::Stop(StopReason::AddressInUse(slug.to_owned()))
        }
        Ok(error) => StepError::Fault(ApiError::from(anyhow::Error::new(error))),
        Err(error) => StepError::Fault(ApiError::from(error)),
    }
}

fn destination<'a>(
    space: &'a str,
    target: Option<(&'a str, &'a str)>,
    selected: bool,
) -> (&'a str, &'a str) {
    if selected {
        target.unwrap_or((space, "general"))
    } else {
        (space, "general")
    }
}

fn destination_path(
    general: &Path,
    target_dir: Option<&Path>,
    selected: bool,
    slug: &str,
) -> PathBuf {
    let directory = if selected {
        target_dir.unwrap_or(general)
    } else {
        general
    };
    directory.join(format!("{slug}.typ"))
}

pub(crate) async fn run(
    state: &AppState,
    operation: &Operation,
    tx: &mut sakka_db::Transaction<'_>,
    job: &category_deletions::Deletion,
    limits: BatchLimits,
    now: i64,
) -> Result<StepDone, StepError> {
    let started = Instant::now();
    let space = job.space.as_str();
    let category = job.category.as_str();
    let target = job
        .target_space
        .as_deref()
        .zip(job.target_category.as_deref());
    let cross_space = target.is_some_and(|(target_space, _)| target_space != space);

    operation
        .enlist(sakka_db::filesystem_mutations::record(tx, operation.id()).await?)
        .await?;
    if sakka_db::posts::category_publishing_in(tx, space, category).await? {
        return Err(StepError::Stop(StopReason::Publishing));
    }
    if let Some((target_space, target_category)) = target
        && sakka_db::categories::get_in(tx, target_space, target_category)
            .await?
            .is_none()
    {
        return Err(StepError::Stop(StopReason::TargetMissing(
            target_category.to_owned(),
        )));
    }

    let moves_to_private_space = if let Some((target_space, _)) = target {
        if target_space != space {
            sakka_db::spaces::get_in(tx, target_space)
                .await?
                .is_some_and(|row| !row.visibility.is_readable_without_role())
        } else {
            false
        }
    } else {
        false
    };
    let general = ensure_general_in(tx, &state.project_dir, space, operation).await?;
    let source = state.project_dir.join("content").join(space).join(category);
    let config = source.join("_category.toml");
    let page = tokio::task::spawn_blocking({
        let source = source.clone();
        let config = config.clone();
        move || take_post_files(&source, &config, limits.posts)
    })
    .await
    .map_err(anyhow::Error::from)??;
    let fileless = if page.finished {
        sakka_db::posts::active_heads_in_category_page_in(
            tx,
            space,
            category,
            &page.slugs,
            (limits.posts - page.slugs.len() + 1) as i64,
        )
        .await?
    } else {
        Vec::new()
    };
    let mut candidates = page.slugs.clone();
    candidates.extend(fileless.iter().cloned());
    let selected = sakka_db::category_deletions::selected_among_in(tx, job.id, &candidates).await?;
    let managed = sakka_db::posts::managed_slugs_among_in(tx, space, category, &candidates).await?;
    let target_dir = target.map(|(target_space, target_category)| {
        state
            .project_dir
            .join("content")
            .join(target_space)
            .join(target_category)
    });

    let mut taken_files = Vec::new();
    let mut taken_fileless = Vec::new();
    let mut journal_bytes: u64 = 0;
    let mut byte_stopped = false;
    for slug in &page.slugs {
        if taken_files.len() >= limits.posts {
            break;
        }
        let (destination_space, destination_category) =
            destination(space, target, selected.contains(slug));
        let old = source.join(format!("{slug}.typ"));
        let new = state
            .project_dir
            .join("content")
            .join(destination_space)
            .join(destination_category)
            .join(format!("{slug}.typ"));
        let bound = post_journal_bound(
            &format!("content/{space}/{category}/{slug}.typ"),
            &format!("content/{destination_space}/{destination_category}/{slug}.typ"),
        );
        if !taken_files.is_empty() && journal_bytes.saturating_add(bound) > limits.journal_bytes {
            byte_stopped = true;
            break;
        }
        journal_bytes = journal_bytes.saturating_add(bound);
        taken_files.push((slug.clone(), old, new));
    }
    if !byte_stopped {
        for slug in &fileless {
            if taken_files.len() + taken_fileless.len() >= limits.posts {
                break;
            }
            taken_fileless.push(slug.clone());
        }
    }
    let more_fileless = fileless.len() > taken_fileless.len();

    let file_slugs: Vec<_> = taken_files
        .iter()
        .map(|(slug, _, _)| slug.clone())
        .collect();
    if let Some(reason) = find_conflict(
        &file_slugs,
        &taken_fileless,
        &selected,
        cross_space,
        |slug| managed.holds(slug),
        |slug| managed.active_here(slug),
    ) {
        return Err(StepError::Stop(reason));
    }
    check_destinations(
        &file_slugs,
        &selected,
        target_dir.as_deref().unwrap_or(&general),
        &general,
    )
    .map_err(StepError::Stop)?;
    for slug in &taken_fileless {
        let destination_path = destination_path(
            &general,
            target_dir.as_deref(),
            selected.contains(slug),
            slug,
        );
        if destination_path.exists() {
            return Err(StepError::Stop(StopReason::AddressInUse(slug.clone())));
        }
    }

    let mut moved_to_general = 0;
    let mut moved_to_target = 0;
    let mut loses_public_readability = false;
    let mut time_stopped = false;
    let mut first = true;
    for (slug, path, new_path) in &taken_files {
        if !first && started.elapsed() >= limits.time {
            time_stopped = true;
            break;
        }
        let path_for_read = path.clone();
        let (raw, fm) = tokio::task::spawn_blocking(move || observe_post(&path_for_read))
            .await
            .map_err(anyhow::Error::from)??;
        let chosen = selected.contains(slug);
        let (destination_space, destination_category) = destination(space, target, chosen);
        let from = PostLocation {
            space: space.to_owned(),
            category: category.to_owned(),
            slug: slug.clone(),
        };
        let withdrawn = if managed.holds(slug) {
            if sakka_db::posts::read_move_file_state_in(tx, &from)
                .await?
                .is_none()
            {
                return Err(StepError::Stop(StopReason::UnmatchedFile(slug.clone())));
            }
            match sakka_db::posts::read_withdrawn_file_in(tx, &from, &raw)
                .await
                .map_err(|error| relocate_error(anyhow::Error::new(error), slug))?
            {
                Some(false) => {
                    return Err(StepError::Stop(StopReason::UnmatchedFile(slug.clone())));
                }
                withdrawn => withdrawn == Some(true),
            }
        } else {
            false
        };
        let new = if withdrawn {
            // The post was taken off the site and the build that was to
            // remove its file failed, so the file still holds the public
            // text. The index row says how the post is listed, and the file
            // goes, as that build would have removed it.
            let mut row = sakka_db::posts::read_move_row_in(tx, &from).await?;
            row.space = destination_space.into();
            row.category = destination_category.into();
            row
        } else {
            // A post whose publication time was refused is not on the public
            // site, so moving it out of public reach changes nothing there.
            if !loses_public_readability && chosen && moves_to_private_space {
                loses_public_readability =
                    sakka_db::publications::posts::released_in(tx, &from, &fm)
                        .await
                        .map_err(|error| relocate_error(anyhow::Error::new(error), slug))?;
            }
            let old = sakka_db::posts::row_from_fm(space, category, slug, &fm, path, None);
            if !managed.holds(slug) {
                sakka_db::posts::upsert_in(tx, &old).await?;
            }
            sakka_db::posts::PostRow {
                space: destination_space.into(),
                category: destination_category.into(),
                ..old
            }
        };
        sakka_db::posts::relocate_in(tx, space, category, slug, &new)
            .await
            .map_err(|error| relocate_error(error, slug))?;
        if withdrawn {
            // The file may have changed since it was checked; text the site
            // did not write is kept.
            if !operation
                .remove_if_holds(path, raw.as_bytes().to_vec())
                .await?
            {
                return Err(StepError::Stop(StopReason::UnmatchedFile(slug.clone())));
            }
        } else {
            operation.move_path(path, new_path).await?;
        }
        if chosen {
            moved_to_target += 1;
        } else {
            moved_to_general += 1;
        }
        first = false;
    }
    if !time_stopped {
        for slug in &taken_fileless {
            if !first && started.elapsed() >= limits.time {
                time_stopped = true;
                break;
            }
            let chosen = selected.contains(slug);
            let (destination_space, destination_category) = destination(space, target, chosen);
            let from = PostLocation {
                space: space.to_owned(),
                category: category.to_owned(),
                slug: slug.clone(),
            };
            let mut row = sakka_db::posts::read_move_row_in(tx, &from).await?;
            row.space = destination_space.into();
            row.category = destination_category.into();
            sakka_db::posts::relocate_in(tx, space, category, slug, &row)
                .await
                .map_err(|error| relocate_error(error, slug))?;
            if chosen {
                moved_to_target += 1;
            } else {
                moved_to_general += 1;
            }
            first = false;
        }
    }
    if loses_public_readability {
        sakka_db::build_revision::mark_privacy_change_in(tx).await?;
    }
    #[cfg(test)]
    if let Some((threshold, when, due)) = TEST_EXIT
        .get()
        .and_then(|values| values.lock().unwrap().get(&state.project_dir).copied())
        && !due
        && job.moved_to_general + job.moved_to_target + moved_to_general + moved_to_target
            >= threshold
    {
        match when {
            TestExit::AfterMoves => std::process::exit(91),
            TestExit::AfterCommit => {
                TEST_EXIT
                    .get()
                    .unwrap()
                    .lock()
                    .unwrap()
                    .get_mut(&state.project_dir)
                    .unwrap()
                    .2 = true;
            }
        }
    }
    let moved = moved_to_general + moved_to_target;
    let posts_done = page.finished && !more_fileless && !byte_stopped && !time_stopped;
    if !posts_done {
        sakka_db::category_deletions::record_progress_in(
            tx,
            job.id,
            &category_deletions::Progress {
                to_general: moved_to_general,
                to_target: moved_to_target,
                remaining: (job.remaining - moved).max(1),
                phase: phase::POSTS,
                now,
            },
        )
        .await?;
        return Ok(StepDone::Continue);
    }
    if moved > 0 && started.elapsed() >= limits.time {
        sakka_db::category_deletions::record_progress_in(
            tx,
            job.id,
            &category_deletions::Progress {
                to_general: moved_to_general,
                to_target: moved_to_target,
                remaining: 0,
                phase: phase::RECORDS,
                now,
            },
        )
        .await?;
        return Ok(StepDone::Continue);
    }

    match sakka_db::posts::carry_category_records_batch_in(
        tx,
        space,
        category,
        "general",
        limits.records,
    )
    .await
    {
        Ok(sakka_db::posts::CarryBatch::Carried { done: false }) => {
            sakka_db::category_deletions::record_progress_in(
                tx,
                job.id,
                &category_deletions::Progress {
                    to_general: moved_to_general,
                    to_target: moved_to_target,
                    remaining: 0,
                    phase: phase::RECORDS,
                    now,
                },
            )
            .await?;
            return Ok(StepDone::Continue);
        }
        Ok(sakka_db::posts::CarryBatch::Collision { slug }) => {
            return Err(StepError::Stop(StopReason::TrashAddressInUse(slug)));
        }
        Ok(sakka_db::posts::CarryBatch::Carried { done: true }) => {}
        Err(DocumentError::PublishingInProgress) => {
            return Err(StepError::Stop(StopReason::Publishing));
        }
        Err(error) => return Err(StepError::Fault(ApiError::from(anyhow::Error::new(error)))),
    }

    sakka_db::categories::delete_in(tx, space, category).await?;
    sakka_db::audit::log_in(
        tx,
        job.acting_user_id,
        sakka_db::audit::actions::CATEGORY_DELETE,
        Some("category"),
        Some(&format!("{space}/{category}")),
        None,
        None,
    )
    .await?;
    if config.is_file() {
        operation.remove(&config).await?;
    }
    if source.exists() {
        operation.remove_empty_dir(&source).await?;
    }
    sakka_db::category_deletions::finish_in(tx, job.id, moved_to_general, moved_to_target, now)
        .await?;
    Ok(StepDone::Finished {
        moved_to_general: job.moved_to_general + moved_to_general,
        moved_to_target: job.moved_to_target + moved_to_target,
    })
}
