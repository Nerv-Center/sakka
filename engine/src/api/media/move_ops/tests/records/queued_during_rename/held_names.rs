//! A rename holds only the names of files that its caller may move.

use super::*;
use crate::api::rbac_http_test::create_test_user;
use sakka_db::media::MediaRow;

/// A site administrator whose only role is `author` in the space `vault`.
const WRITER: &str = "vault-writer";

/// [`fixture`] with [`WRITER`], whose session is returned last, and the private
/// space `closed`, where the first account is an author.
async fn two_accounts() -> (TempDir, Arc<AppState>, i64, String, String) {
    let (tmp, state, owner, session) = fixture().await;
    seed_space(&state.pool, tmp.path(), "vault", "public").await;
    seed_space(&state.pool, tmp.path(), "closed", "private").await;
    grant_space_role(&state.pool, owner, "closed", "author").await;
    let role = sakka_db::users::Role::Admin;
    let (writer, writer_session) = create_test_user(&state.pool, WRITER, role).await;
    grant_space_role(&state.pool, writer, "vault", "author").await;
    (tmp, state, owner, session, writer_session)
}

/// Upload `name` with a media row of `owner`.
async fn upload_with_row(state: &AppState, name: &str, owner: i64, is_private: bool) {
    upload(state, name).await;
    let row = MediaRow {
        filename: name.into(),
        content_type: "image/png".into(),
        size: 12,
        sha256: name.into(),
        uploaded_at: 1,
        uploaded_by: Some(owner),
        backend: "local".into(),
        is_private,
        probe_json: None,
    };
    sakka_db::media::upsert(&state.pool, &row).await.unwrap();
}

fn single(from: &str, to: &str) -> (&'static str, Value) {
    ("/admin/media/move", json!({"from": from, "to": to}))
}

fn bulk(names: &[&str], space: &str) -> (&'static str, Value) {
    (
        "/admin/media/bulk-move",
        json!({"filenames": names, "target_space": space}),
    )
}

fn start(state: &Arc<AppState>, session: &str, (path, body): (&'static str, Value)) -> Request {
    let (state, session) = (state.clone(), session.to_owned());
    tokio::spawn(async move { answer(&state, &session, path, body).await })
}

/// Files that [`WRITER`] may not move, with the answer to a request for one.
async fn files_of_others(
    state: &AppState,
    owner: i64,
) -> [(&'static str, StatusCode, &'static str); 4] {
    upload(state, "closed/a.png").await;
    upload_with_row(state, "secret.png", owner, true).await;
    upload_with_row(state, "news/secret.png", owner, true).await;
    let no_role = "no write access to space 'news'";
    [
        ("closed/a.png", StatusCode::NOT_FOUND, "Space not found"),
        (
            "closed/missing.png",
            StatusCode::NOT_FOUND,
            "Space not found",
        ),
        ("secret.png", StatusCode::NOT_FOUND, "Media file not found"),
        ("news/secret.png", StatusCode::FORBIDDEN, no_role),
    ]
}

/// The writer's own file is first, so it would keep the request busy while the
/// other name is held.
#[tokio::test]
async fn a_bulk_move_does_not_hold_up_a_post_whose_file_the_caller_may_not_move() {
    let (_tmp, state, owner, session, writer_session) = two_accounts().await;
    upload(&state, "own.png").await;
    upload(&state, "closed/a.png").await;
    let first = create_record(&state, owner, "closed", "entry").await;
    let post = save(&state, owner, &first, "#media(\"closed/a.png\")").await;

    let (started, resume) = install("media-bulk-move-next-file", WRITER);
    let request = bulk(&["own.png", "closed/a.png"], "vault");
    let mut moving = start(&state, &writer_session, request);
    let ended = tokio::time::timeout(HANG_LIMIT, async {
        tokio::select! {
            ended = &mut moving => Some(ended.unwrap()),
            reached = started => {
                reached.unwrap();
                None
            }
        }
    });
    let ended = ended.await.unwrap();
    let published = publish(&state, &session, &post).await;
    let (status, body) = match ended {
        Some(answer) => answer,
        None => {
            resume.send(()).unwrap();
            moving.await.unwrap()
        }
    };

    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body, json!({"error": "Space not found"}));
    assert!(stored(&state, "own.png").await);
    assert!(!stored(&state, "vault/own.png").await);
    assert_eq!(published.0, StatusCode::ACCEPTED, "{}", published.1);
}

/// A move that holds a name first waits for the publications being queued.
#[tokio::test]
async fn a_refused_move_never_holds_the_name() {
    let (_tmp, state, owner, _, writer_session) = two_accounts().await;
    let files = files_of_others(&state, owner).await;
    let _publishing = state.media_renames.publishing().await;
    for (name, status, text) in files {
        for request in [single(name, "vault/x.png"), bulk(&[name], "vault")] {
            let path = request.0;
            let moving = start(&state, &writer_session, request);
            let ended = tokio::time::timeout(HANG_LIMIT, moving).await;
            let (answered, body) = ended
                .unwrap_or_else(|_| panic!("{path} waited to hold {name}"))
                .unwrap();
            assert_eq!(answered, status, "{path} {name}: {body}");
            assert_eq!(body, json!({"error": text}), "{path} {name}");
        }
    }
}

/// A hidden file answers like a missing one, and a request that no caller could
/// make is refused for that before the file is looked at.
#[tokio::test]
async fn the_answers_to_a_refused_move() {
    let (_tmp, state, owner, _, writer_session) = two_accounts().await;
    for (name, status, text) in files_of_others(&state, owner).await {
        for (path, body) in [single(name, "vault/x.png"), bulk(&[name], "vault")] {
            let (answered, body) = answer(&state, &writer_session, path, body).await;
            assert_eq!(answered, status, "{path} {name}: {body}");
            assert_eq!(body, json!({"error": text}), "{path} {name}");
        }
        let (path, body) = single(name, name);
        let (answered, body) = answer(&state, &writer_session, path, body).await;
        assert_eq!(answered, StatusCode::BAD_REQUEST, "{name}: {body}");
        for to in ["vault/x.exe", "../x.png"] {
            let (path, body) = single(name, to);
            let (answered, body) = answer(&state, &writer_session, path, body).await;
            assert_eq!(answered, StatusCode::BAD_REQUEST, "{name} {to}: {body}");
        }
    }
    let missing = ["missing.png", "news/missing.png"];
    for name in missing {
        let (path, body) = single(name, "vault/x.png");
        let (answered, body) = answer(&state, &writer_session, path, body).await;
        assert_eq!(answered, StatusCode::INTERNAL_SERVER_ERROR, "{name}");
        assert_eq!(body, json!({"error": "Internal server error"}), "{name}");
    }
}

/// A site administrator needs no role to move a public file out of a space that
/// everybody can read.
#[tokio::test]
async fn a_move_by_a_site_administrator_without_a_role_holds_the_name() {
    for (request, pause) in [
        (single("news/a.png", "vault/a.png"), "media-move-metadata"),
        (bulk(&["news/a.png"], "vault"), "media-bulk-move-metadata"),
    ] {
        let (_tmp, state, owner, session, writer_session) = two_accounts().await;
        upload_with_row(&state, "news/a.png", owner, false).await;
        let first = create_record(&state, owner, "news", "entry").await;
        let post = save(&state, owner, &first, "#media(\"news/a.png\")").await;

        let (started, resume) = install(pause, WRITER);
        let mut moving = start(&state, &writer_session, request);
        tokio::time::timeout(HANG_LIMIT, async {
            tokio::select! {
                ended = &mut moving => panic!("the move ended: {ended:?}"),
                reached = started => reached.unwrap(),
            }
        })
        .await
        .unwrap();
        assert_eq!(held(&state).await, ["news/a.png"]);
        assert_waits_for_rename(publish(&state, &session, &post).await);
        finish((moving, resume)).await;
        assert!(stored(&state, "vault/a.png").await);
    }
}

/// The name of such a file is not held, so the file stays even when the check
/// would pass later in the request. A size that is not a number makes the row
/// unreadable, which only SQLite can store.
#[cfg(not(feature = "postgres"))]
#[tokio::test]
async fn a_bulk_move_leaves_a_file_whose_check_failed() {
    let (_tmp, state, owner, session) = fixture().await;
    upload(&state, "d.png").await;
    upload_with_row(&state, "c.png", owner, false).await;
    let set_size = async |size: &str| {
        sqlx::query("UPDATE media SET size=$1 WHERE filename='c.png'")
            .bind(size)
            .execute(&state.pool)
            .await
            .unwrap();
    };
    set_size("unreadable").await;

    let (started, resume) = install("media-bulk-move-next-file", OPERATOR);
    let request = bulk(&["c.png", "a.png", "c.png", "d.png"], "news");
    let moving = start(&state, &session, request);
    let reached = tokio::time::timeout(HANG_LIMIT, started).await;
    reached.unwrap().unwrap();
    let names = held(&state).await;
    set_size("12").await;
    resume.send(()).unwrap();
    let (status, body) = moving.await.unwrap();

    assert_eq!(status, StatusCode::OK, "{body}");
    let failure = json!({"filename":"c.png","status":500,"error":"Internal server error"});
    assert_eq!(body["failed"], json!([failure, failure]), "{body}");
    assert_eq!(
        body["moved"],
        json!([
            {"from":"a.png","to":"news/a.png"},
            {"from":"d.png","to":"news/d.png"},
        ]),
    );
    assert!(stored(&state, "c.png").await);
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(!names.contains(&"c.png".to_owned()), "{names:?}");
}
