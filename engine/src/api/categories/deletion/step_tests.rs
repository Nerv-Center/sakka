//! Background category deletion moves a bounded batch and records its progress.

use super::step::{self, BatchLimits, StepDone, StepError, StopReason};
use crate::api::rbac_http_test::{create_test_user, grant_space_role, make_state, seed_space};
use crate::serve::AppState;
use sakka_db::category_deletions::{self, BatchStart, NewDeletion};
use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tempfile::TempDir;

async fn step(
    state: &Arc<AppState>,
    id: i64,
    limits: BatchLimits,
    now: i64,
) -> Result<StepDone, StepError> {
    let captured = Arc::new(Mutex::new(None));
    let captured_in = captured.clone();
    let state_in = state.clone();
    let result = crate::api::mutation::run(state.clone(), move |operation| async move {
        let batch = category_deletions::begin_batch(&state_in.pool, id)
            .await
            .map_err(crate::api::ApiError::from)?;
        let BatchStart::Granted(mut tx, job) = batch else {
            panic!("category deletion batch was not granted");
        };
        match step::run(&state_in, &operation, &mut tx, &job, limits, now).await {
            Ok(done) => {
                operation.finish(tx.commit().await).await?;
                Ok(done)
            }
            Err(error) => {
                let response_error = match &error {
                    StepError::Stop(reason) => reason.request_error(),
                    StepError::Fault(_) => crate::api::ApiError::internal("step failed"),
                };
                *captured_in.lock().unwrap() = Some(error);
                drop(tx);
                Err(response_error)
            }
        }
    })
    .await;
    match captured.lock().unwrap().take() {
        Some(error) => Err(error),
        None => result.map_err(StepError::Fault),
    }
}

async fn legacy_job(
    tmp: &TempDir,
    target: Option<(&str, &str)>,
    selected: &[&str],
) -> (Arc<AppState>, i64, i64) {
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (user_id, _) = create_test_user(&state.pool, "editor", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, user_id, "news", "editor").await;
    sqlx::query("INSERT INTO categories(space,slug,name) VALUES('news','articles','Articles')")
        .execute(&state.pool)
        .await
        .unwrap();
    for index in 0..7 {
        let slug = format!("post-{index}");
        crate::api::rbac_http_test::seed_post_with_file(
            &state.pool,
            tmp.path(),
            "news",
            "articles",
            &slug,
            user_id,
            false,
            "public",
        )
        .await;
    }
    let selected: Vec<String> = selected.iter().map(|slug| (*slug).to_owned()).collect();
    let mut tx = sakka_db::begin_write(&state.pool).await.unwrap();
    let job = category_deletions::insert_in(
        &mut tx,
        &NewDeletion {
            space: "news",
            category: "articles",
            target,
            user_id,
            username: "editor",
            selected: &selected,
            remaining: 7,
            now: 1,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    (state, user_id, job.id)
}

fn files_in(path: &Path) -> usize {
    std::fs::read_dir(path)
        .map(|entries| entries.count())
        .unwrap_or(0)
}

#[tokio::test]
async fn a_step_moves_at_most_the_post_limit() {
    let tmp = TempDir::new().unwrap();
    let (state, user_id, id) = legacy_job(&tmp, None, &[]).await;
    let limits = BatchLimits {
        posts: 3,
        journal_bytes: 2 * 1024 * 1024,
        records: 500,
        time: Duration::from_secs(3600),
    };

    assert_eq!(
        step(&state, id, limits, 2).await.unwrap(),
        StepDone::Continue
    );
    assert_eq!(files_in(&tmp.path().join("content/news/general")), 3);
    let progress: (i64, i64) =
        sqlx::query_as("SELECT remaining,moved_to_general FROM category_deletions WHERE id=$1")
            .bind(id)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(progress, (4, 3));

    assert_eq!(
        step(&state, id, limits, 3).await.unwrap(),
        StepDone::Continue
    );
    assert_eq!(
        step(&state, id, limits, 4).await.unwrap(),
        StepDone::Finished {
            moved_to_general: 7,
            moved_to_target: 0,
        }
    );
    assert!(
        !sakka_db::categories::exists(&state.pool, "news", "articles")
            .await
            .unwrap()
    );
    assert!(!tmp.path().join("content/news/articles").exists());
    let state_name: String = sqlx::query_scalar("SELECT state FROM category_deletions WHERE id=$1")
        .bind(id)
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(state_name, "finished");
    let recorded: (i64, i64, i64) = sqlx::query_as(
        "SELECT moved_to_general,moved_to_target,remaining FROM category_deletions WHERE id=$1",
    )
    .bind(id)
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(
        recorded,
        (7, 0, 0),
        "the last step's moves are in the job row"
    );
    let audit: (i64, Option<i64>) = sqlx::query_as(
        "SELECT COUNT(*),MIN(user_id) FROM audit_log WHERE action='category.delete'",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(audit, (1, Some(user_id)));
}

#[tokio::test]
async fn a_batch_ends_when_its_time_is_up() {
    let tmp = TempDir::new().unwrap();
    let (state, _, id) = legacy_job(&tmp, None, &[]).await;
    let limits = BatchLimits {
        posts: 500,
        journal_bytes: BatchLimits::DEFAULT.journal_bytes,
        records: BatchLimits::DEFAULT.records,
        time: Duration::ZERO,
    };

    for remaining in [6_i64, 5, 4, 3, 2, 1] {
        assert_eq!(
            step(&state, id, limits, 2).await.unwrap(),
            StepDone::Continue
        );
        assert_eq!(
            files_in(&tmp.path().join("content/news/general")),
            7 - remaining as usize
        );
        let progress: (i64, String) =
            sqlx::query_as("SELECT remaining,phase FROM category_deletions WHERE id=$1")
                .bind(id)
                .fetch_one(&state.pool)
                .await
                .unwrap();
        assert_eq!(progress, (remaining, "posts".into()));
    }

    assert_eq!(
        step(&state, id, limits, 2).await.unwrap(),
        StepDone::Continue
    );
    let progress: (i64, String) =
        sqlx::query_as("SELECT remaining,phase FROM category_deletions WHERE id=$1")
            .bind(id)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(progress, (0, "records".into()));
    assert_eq!(files_in(&tmp.path().join("content/news/general")), 7);

    assert_eq!(
        step(&state, id, limits, 2).await.unwrap(),
        StepDone::Finished {
            moved_to_general: 7,
            moved_to_target: 0,
        }
    );
}

#[tokio::test]
async fn a_step_stops_at_the_journal_byte_limit() {
    let tmp = TempDir::new().unwrap();
    let (state, _, id) = legacy_job(&tmp, None, &[]).await;
    let bound = step::post_journal_bound(
        "content/news/articles/post-0.typ",
        "content/news/general/post-0.typ",
    );
    let limits = BatchLimits {
        posts: 500,
        journal_bytes: 3 * bound,
        records: 500,
        time: Duration::from_secs(3600),
    };
    assert_eq!(
        step(&state, id, limits, 2).await.unwrap(),
        StepDone::Continue
    );
    assert_eq!(files_in(&tmp.path().join("content/news/general")), 3);
}

#[tokio::test]
async fn selected_posts_move_to_the_target() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (user_id, _) = create_test_user(&state.pool, "editor", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, user_id, "news", "editor").await;
    sqlx::query("INSERT INTO categories(space,slug,name) VALUES('news','articles','Articles')")
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO categories(space,slug,name) VALUES('news','archive','Archive')")
        .execute(&state.pool)
        .await
        .unwrap();
    for index in 0..7 {
        let slug = format!("post-{index}");
        crate::api::rbac_http_test::seed_post_with_file(
            &state.pool,
            tmp.path(),
            "news",
            "articles",
            &slug,
            user_id,
            false,
            "public",
        )
        .await;
    }
    let selected = vec!["post-1".to_owned()];
    let mut tx = sakka_db::begin_write(&state.pool).await.unwrap();
    let job = category_deletions::insert_in(
        &mut tx,
        &NewDeletion {
            space: "news",
            category: "articles",
            target: Some(("news", "archive")),
            user_id,
            username: "editor",
            selected: &selected,
            remaining: 7,
            now: 1,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(
        step(
            &state,
            job.id,
            BatchLimits {
                time: Duration::from_secs(3600),
                ..BatchLimits::DEFAULT
            },
            2,
        )
        .await
        .unwrap(),
        StepDone::Finished {
            moved_to_general: 6,
            moved_to_target: 1,
        }
    );
    assert!(tmp.path().join("content/news/archive/post-1.typ").exists());
}

#[tokio::test]
async fn a_step_stops_when_the_target_category_is_gone() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (user_id, _) = create_test_user(&state.pool, "editor", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, user_id, "news", "editor").await;
    for category in [("articles", "Articles"), ("archive", "Archive")] {
        sqlx::query("INSERT INTO categories(space,slug,name) VALUES('news',$1,$2)")
            .bind(category.0)
            .bind(category.1)
            .execute(&state.pool)
            .await
            .unwrap();
    }
    for index in 0..7 {
        let slug = format!("post-{index}");
        crate::api::rbac_http_test::seed_post_with_file(
            &state.pool,
            tmp.path(),
            "news",
            "articles",
            &slug,
            user_id,
            false,
            "public",
        )
        .await;
    }
    let selected = vec!["post-1".to_owned()];
    let mut tx = sakka_db::begin_write(&state.pool).await.unwrap();
    let job = category_deletions::insert_in(
        &mut tx,
        &NewDeletion {
            space: "news",
            category: "articles",
            target: Some(("news", "archive")),
            user_id,
            username: "editor",
            selected: &selected,
            remaining: 7,
            now: 1,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    sqlx::query("DELETE FROM categories WHERE space='news' AND slug='archive'")
        .execute(&state.pool)
        .await
        .unwrap();

    let result = step(
        &state,
        job.id,
        BatchLimits {
            time: Duration::from_secs(3600),
            ..BatchLimits::DEFAULT
        },
        2,
    )
    .await;
    assert!(matches!(
        result,
        Err(StepError::Stop(StopReason::TargetMissing(ref slug))) if slug == "archive"
    ));
    assert_eq!(files_in(&tmp.path().join("content/news/articles")), 7);
}

#[tokio::test]
async fn a_step_waits_while_a_post_is_publishing() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, _, first) = super::super::record_tests::fixture(&tmp, true).await;
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    sakka_db::publications::posts::enqueue_post(
        &state.pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let mut tx = sakka_db::begin_write(&state.pool).await.unwrap();
    let job = category_deletions::insert_in(
        &mut tx,
        &NewDeletion {
            space: "news",
            category: "articles",
            target: None,
            user_id: owner,
            username: "owner",
            selected: &[],
            remaining: 1,
            now: 1,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let result = step(
        &state,
        job.id,
        BatchLimits {
            time: Duration::from_secs(3600),
            ..BatchLimits::DEFAULT
        },
        2,
    )
    .await;
    assert!(matches!(
        result,
        Err(StepError::Stop(StopReason::Publishing))
    ));
    assert!(tmp.path().join("content/news/articles/entry.typ").exists());
}

#[tokio::test]
async fn an_occupied_destination_stops_the_step() {
    let tmp = TempDir::new().unwrap();
    let (state, _, id) = legacy_job(&tmp, None, &[]).await;
    std::fs::write(
        tmp.path().join("content/news/general/post-2.typ"),
        b"occupied",
    )
    .unwrap();
    // A batch takes posts in folder order, so it takes the whole category to
    // be sure of reaching post-2.
    let limits = BatchLimits {
        posts: 7,
        journal_bytes: 2 * 1024 * 1024,
        records: 500,
        time: Duration::from_secs(3600),
    };
    let result = step(&state, id, limits, 2).await;
    assert!(matches!(
        result,
        Err(StepError::Stop(StopReason::AddressInUse(ref slug))) if slug == "post-2"
    ));
    assert!(!tmp.path().join("content/news/general/post-0.typ").exists());
    assert!(tmp.path().join("content/news/articles/post-0.typ").exists());
}

#[tokio::test]
async fn a_stop_after_some_moves_puts_their_files_back() {
    let tmp = TempDir::new().unwrap();
    let (state, user_id, id) = legacy_job(&tmp, None, &[]).await;
    sqlx::query("INSERT INTO categories(space,slug,name) VALUES('news','general','General')")
        .execute(&state.pool)
        .await
        .unwrap();
    crate::api::rbac_http_test::seed_post_with_file(
        &state.pool,
        tmp.path(),
        "news",
        "general",
        "post-6",
        user_id,
        false,
        "public",
    )
    .await;
    std::fs::remove_file(tmp.path().join("content/news/general/post-6.typ")).unwrap();

    let limits = BatchLimits {
        posts: 7,
        journal_bytes: BatchLimits::DEFAULT.journal_bytes,
        records: BatchLimits::DEFAULT.records,
        time: Duration::from_secs(3600),
    };
    let result = step(&state, id, limits, 2).await;
    assert!(matches!(
        result,
        Err(StepError::Stop(StopReason::AddressInUse(ref slug))) if slug == "post-6"
    ));
    assert_eq!(files_in(&tmp.path().join("content/news/articles")), 7);
    assert_eq!(
        std::fs::read_dir(tmp.path().join("content/news/general"))
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.path().extension().and_then(|ext| ext.to_str()) == Some("typ"))
            .count(),
        0
    );
}

#[test]
fn find_conflict_names_unmatched_files_and_cross_space_posts() {
    let files = ["a".to_owned(), "b".to_owned()];
    let fileless = ["c".to_owned()];
    let holds = |slug: &str| matches!(slug, "a" | "b" | "c");
    assert_eq!(
        step::find_conflict(
            &files,
            &fileless,
            &HashSet::new(),
            false,
            holds,
            |slug| slug == "b",
        ),
        Some(StopReason::UnmatchedFile("a".into()))
    );
    let selected = HashSet::from(["b".to_owned()]);
    assert_eq!(
        step::find_conflict(&files, &fileless, &selected, true, holds, |_| true),
        Some(StopReason::CrossSpace("b".into()))
    );
    let selected = HashSet::from(["c".to_owned()]);
    assert_eq!(
        step::find_conflict(&files, &fileless, &selected, true, holds, |_| true),
        Some(StopReason::CrossSpace("c".into()))
    );
    assert_eq!(
        step::find_conflict(&files, &fileless, &selected, false, holds, |_| true),
        None
    );
}

#[test]
fn limits_default_unless_set_for_the_project() {
    let tmp = TempDir::new().unwrap();
    let other = tmp.path().join("other");
    assert_eq!(step::limits(tmp.path()), BatchLimits::DEFAULT);
    let custom = BatchLimits {
        posts: 2,
        journal_bytes: 3,
        records: 4,
        time: Duration::from_secs(3600),
    };
    step::set_test_limits(tmp.path(), custom);
    assert_eq!(step::limits(tmp.path()), custom);
    assert_eq!(step::limits(&other), BatchLimits::DEFAULT);
}

/// Write post-0 of a legacy job with a publication time that is due, and
/// refuse that time when `refused`: its scheduler lost access before it was
/// due, so the post stays off the public site.
async fn schedule_post_0(state: &AppState, project: &Path, refused: bool, scheduled_by: i64) {
    let publish_at = "2020-01-01T00:00:00Z";
    std::fs::write(
        project.join("content/news/articles/post-0.typ"),
        format!(
            "---\ntitle = \"post-0\"\ndate = \"2026-01-01\"\ndraft = false\n\
             visibility = \"public\"\npublish_at = \"{publish_at}\"\n---\n\n= post-0\n\nTest content.\n"
        ),
    )
    .unwrap();
    sqlx::query(
        "UPDATE posts SET publish_at=$1, access_lost_at=$2, scheduled_by=$3 \
         WHERE space='news' AND category='articles' AND slug='post-0'",
    )
    .bind(publish_at)
    .bind(refused.then_some(1_i64))
    .bind(scheduled_by)
    .execute(&state.pool)
    .await
    .unwrap();
}

/// Move post-0 into the private space `vault` and the other posts to General.
/// Says whether the public pages are still served afterwards.
async fn move_post_0_to_a_private_space(refused: bool) -> bool {
    let tmp = TempDir::new().unwrap();
    let (state, user_id, id) = legacy_job(&tmp, Some(("vault", "shelf")), &["post-0"]).await;
    seed_space(&state.pool, tmp.path(), "vault", "private").await;
    grant_space_role(&state.pool, user_id, "vault", "editor").await;
    sqlx::query("INSERT INTO categories(space,slug,name) VALUES('vault','shelf','Shelf')")
        .execute(&state.pool)
        .await
        .unwrap();
    schedule_post_0(&state, tmp.path(), refused, user_id).await;
    // A build has published everything so far.
    let revision = sakka_db::build_revision::read(&state.pool).await.unwrap();
    let mut published = sakka_db::build_revision::guard(&state.pool, revision)
        .await
        .unwrap();
    sakka_db::build_revision::mark_published_in(&mut published, revision)
        .await
        .unwrap();
    published.commit().await.unwrap();
    assert!(
        sakka_db::build_revision::public_pages_ready(&state.pool)
            .await
            .unwrap()
    );
    let limits = BatchLimits {
        time: Duration::from_secs(3600),
        ..BatchLimits::DEFAULT
    };
    assert_eq!(
        step(&state, id, limits, 2).await.unwrap(),
        StepDone::Finished {
            moved_to_general: 6,
            moved_to_target: 1,
        }
    );
    assert!(tmp.path().join("content/vault/shelf/post-0.typ").exists());
    sakka_db::build_revision::public_pages_ready(&state.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_public_post_moved_to_a_private_space_closes_the_public_pages_until_a_build() {
    assert!(!move_post_0_to_a_private_space(false).await);
}

#[tokio::test]
async fn a_post_whose_publication_time_was_refused_leaves_the_public_pages_open() {
    assert!(move_post_0_to_a_private_space(true).await);
}

#[tokio::test]
async fn a_moved_post_keeps_its_refused_publication_time_and_its_scheduler() {
    let tmp = TempDir::new().unwrap();
    let (state, user_id, id) = legacy_job(&tmp, None, &[]).await;
    schedule_post_0(&state, tmp.path(), true, user_id).await;
    let limits = BatchLimits {
        time: Duration::from_secs(3600),
        ..BatchLimits::DEFAULT
    };
    step(&state, id, limits, 2).await.unwrap();
    let kept: (Option<i64>, Option<i64>) = sqlx::query_as(
        "SELECT access_lost_at, scheduled_by FROM posts \
         WHERE space='news' AND category='general' AND slug='post-0'",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(kept, (Some(1), Some(user_id)));
}
