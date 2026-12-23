//! Rights that change while a file arrives.

use super::*;
use crate::api::media::destination::tests::private_space::{self, COLD_DEFAULT, stored};
use crate::api::write_after_revocation::check_points::pause_at;
use sakka_db::grant_authority::GrantActor;

/// Runs `end` while two files arrive, one of which is stored already, and
/// expects both to be refused.
async fn both_refused_after<F: Future<Output = ()>>(
    end: impl FnOnce(Arc<AppState>, String, i64) -> F,
) {
    let (project, state, session) = upload_fixture().await;
    // The last administrator cannot be disabled.
    create_test_user(&state.pool, "other-admin", sakka_db::users::Role::Admin).await;
    let id = sqlx::query_scalar("SELECT id FROM users WHERE username = 'storage-admin'")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    tokio::time::pause();
    let first = OpenUpload::receiving(&state, &session, "known.pdf").await;
    assert_eq!(first.finish().await.0, StatusCode::OK);

    let known = OpenUpload::receiving(&state, &session, "known.pdf").await;
    let new = OpenUpload::receiving(&state, &session, "new.pdf").await;
    working(end(state.clone(), session, id)).await;
    for upload in [known, new] {
        let (status, body) = upload.finish().await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
        assert!(!body.contains(".pdf"), "{body}");
    }
    assert!(!is_stored(&state, "new.pdf").await);
    assert!(!project.path().join("media").join("new.pdf").exists());
    until(|| temporary_files(project.path()).is_empty()).await;
}

#[tokio::test]
async fn a_session_that_ends_while_a_file_arrives_refuses_the_file() {
    both_refused_after(|state, session, _| async move {
        sakka_db::sessions::delete(&state.pool, &session)
            .await
            .unwrap();
    })
    .await;
}

#[tokio::test]
async fn an_account_disabled_while_a_file_arrives_refuses_the_file() {
    both_refused_after(|state, _, id| async move {
        sakka_db::users::set_disabled_authorized(&state.pool, id, true, GrantActor::GlobalToken)
            .await
            .unwrap();
        let user = sakka_db::users::find_by_id(&state.pool, id).await.unwrap();
        assert!(user.unwrap().disabled);
    })
    .await;
}

/// Uploads to the public space `news`, which turns private meanwhile.
async fn upload_as_the_space_turns_private(
    media: &str,
) -> (StatusCode, String, Option<(String, bool)>) {
    let (_project, state, session) = private_space::fixture(media).await;
    tokio::time::pause();
    let upload = OpenUpload::open(
        crate::api::router(state.clone()),
        request(&session, Body::empty()).map(|_| ()),
        text_part("space", "news") + &file_start("late.pdf"),
    )
    .await;
    upload.send(" ").await;
    working(
        sqlx::query("UPDATE spaces SET visibility = 'private' WHERE slug = 'news'")
            .execute(&state.pool),
    )
    .await
    .unwrap();
    let (status, body) = upload.finish().await;
    (status, body, working(stored(&state, "news/late.pdf")).await)
}

#[tokio::test]
async fn a_space_turned_private_while_a_file_arrives_takes_it_to_local_storage() {
    let media = format!("{COLD_DEFAULT}{BOTH_BACKENDS}");
    let (status, body, row) = upload_as_the_space_turns_private(&media).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(row, Some(("local".into(), true)));
}

#[tokio::test]
async fn a_space_turned_private_while_a_file_arrives_refuses_it_without_local_storage() {
    let (status, body, row) = upload_as_the_space_turns_private(COLD_DEFAULT).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(
        body.contains("Private spaces need local storage."),
        "{body}"
    );
    assert_eq!(row, None);
}

#[tokio::test]
async fn an_access_check_that_hangs_ends_an_upload_after_30_seconds() {
    let (_project, state, session) = upload_fixture().await;
    tokio::time::pause();
    let (_armed, pause) = pause_at("storage-admin", 0);
    let app = crate::api::router(state.clone());
    let body = format!("{}{END}", file_start("late.pdf"));
    let answer = tokio::spawn(app.oneshot(request(&session, Body::from(body))));
    let (_, label) = working(pause.started).await.unwrap();
    assert_eq!(label, "after-gate");
    let held = Instant::now();
    let answer = answer.await.unwrap().unwrap();
    assert_eq!(answer.status(), StatusCode::GATEWAY_TIMEOUT);
    assert!(held.elapsed() < Duration::from_secs(31));
    assert!(!is_stored(&state, "late.pdf").await);
    drop(pause.resume);
}
