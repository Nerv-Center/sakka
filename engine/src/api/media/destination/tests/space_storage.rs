//! An upload that names no storage takes the one chosen for its space.

use super::private_space::{fixture, send, stored};
use super::*;
use std::convert::Infallible;

mod made_public;

/// The instance default is S3, so a space without a choice keeps a private
/// file on `local` and a public one on `cold`.
const STORAGES: &str = "
[media]
default_upload_backend = 'cold'
[media.backends.cold]
type = 's3'
[media.backends.frost]
type = 's3'
[media.backends.local]
type = 'local'
[media.backends.archive]
type = 'local'
";

async fn choose(state: &AppState, space: &str, storage: Option<&str>) {
    let changed = sqlx::query("UPDATE spaces SET backend_name=$1 WHERE slug=$2")
        .bind(storage)
        .bind(space)
        .execute(&state.pool)
        .await
        .unwrap();
    assert_eq!(changed.rows_affected(), 1, "{space}");
}

async fn storage_of(state: &AppState, name: &str) -> Option<String> {
    stored(state, name).await.map(|(storage, _)| storage)
}

/// A request with a space and a file, and nothing else, is what the editor
/// sends.
#[tokio::test]
async fn an_upload_takes_the_storage_chosen_for_its_space() {
    for (choice, private, public) in [
        (Some("frost"), "frost", "frost"),
        (Some("archive"), "archive", "archive"),
        (None, "local", "cold"),
        (Some(""), "local", "cold"),
    ] {
        let (_project, state, session) = fixture(STORAGES).await;
        for space in ["vault", "news"] {
            choose(&state, space, choice).await;
        }
        for (space, expected, is_private) in [("vault", private, true), ("news", public, false)] {
            let parts = [text_part("space", space), file_part("doc.pdf")];
            let (status, body) = send(&state, &session, &parts).await;
            assert_eq!(status, StatusCode::OK, "{choice:?} {space}: {body}");
            assert_eq!(
                stored(&state, &format!("{space}/doc.pdf")).await,
                Some((expected.into(), is_private)),
                "{choice:?} {space}"
            );
        }
    }
}

#[tokio::test]
async fn the_storage_a_request_names_overrides_the_space_choice() {
    let (_project, state, session) = fixture(STORAGES).await;
    choose(&state, "news", Some("archive")).await;
    let parts = [
        text_part("space", "news"),
        text_part("backend", "frost"),
        file_part("named.pdf"),
    ];
    let (status, body) = send(&state, &session, &parts).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        storage_of(&state, "news/named.pdf").await.as_deref(),
        Some("frost")
    );
}

#[tokio::test]
async fn each_space_of_one_request_takes_its_own_storage() {
    let (_project, state, session) = fixture(STORAGES).await;
    choose(&state, "vault", Some("archive")).await;
    choose(&state, "news", Some("frost")).await;
    let parts = [
        file_part("root.pdf"),
        text_part("space", "vault"),
        file_part("closed.pdf"),
        text_part("space", "news"),
        file_part("open.pdf"),
    ];
    let (status, body) = send(&state, &session, &parts).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    for (name, storage) in [
        ("root.pdf", "cold"),
        ("vault/closed.pdf", "archive"),
        ("news/open.pdf", "frost"),
    ] {
        assert_eq!(
            storage_of(&state, name).await.as_deref(),
            Some(storage),
            "{name}"
        );
    }
}

/// The refusal names the storage only to an instance administrator, who is the
/// one account that can see the storages.
#[tokio::test]
async fn a_space_storage_that_is_not_available_refuses_the_upload() {
    let (project, state, writer) = fixture(STORAGES).await;
    let role = sakka_db::users::Role::Admin;
    let (id, admin) = create_test_user(&state.pool, "storage-admin", role).await;
    for space in ["vault", "news"] {
        crate::api::rbac_http_test::grant_space_role(&state.pool, id, space, "space-admin").await;
    }
    for (choice, saved) in [
        ("gone", STORAGES.to_owned()),
        // Loaded at start, then removed from the saved settings.
        (
            "frost",
            STORAGES.replace("[media.backends.frost]\ntype = 's3'\n", ""),
        ),
    ] {
        save_config(project.path(), &saved);
        for space in ["vault", "news"] {
            choose(&state, space, Some(choice)).await;
            for (session, refusal) in [
                (
                    &writer,
                    "The storage of this space is not available. Contact an administrator."
                        .to_owned(),
                ),
                (
                    &admin,
                    format!(
                        "The storage '{choice}' of this space is not available. \
                         Choose another one on the space's page."
                    ),
                ),
            ] {
                let parts = [text_part("space", space), file_part("refused.pdf")];
                let (status, body) = send(&state, session, &parts).await;
                assert_eq!(status, StatusCode::CONFLICT, "{choice} {space}: {body}");
                assert!(body.contains(&refusal), "{choice} {space}: {body}");
                if session == &writer {
                    assert!(!body.contains(choice), "{body}");
                }
                let name = format!("{space}/refused.pdf");
                assert_eq!(storage_of(&state, &name).await, None);
                assert!(!project.path().join("media").join(&name).exists());
            }
        }
    }
}

#[tokio::test]
async fn the_expected_default_of_an_upload_is_the_space_storage() {
    let (_project, state, session) = fixture(STORAGES).await;
    choose(&state, "vault", Some("frost")).await;
    choose(&state, "news", Some("archive")).await;
    for (space, expected, status) in [
        ("vault", "frost", StatusCode::OK),
        ("vault", "local", StatusCode::CONFLICT),
        ("news", "archive", StatusCode::OK),
        ("news", "cold", StatusCode::CONFLICT),
    ] {
        let name = format!("expects-{expected}.pdf");
        let parts = [
            text_part("space", space),
            text_part("expected_default", expected),
            file_part(&name),
        ];
        let (actual, body) = send(&state, &session, &parts).await;
        assert_eq!(actual, status, "{space} {expected}: {body}");
        let accepted = (status == StatusCode::OK).then(|| expected.to_owned());
        assert_eq!(
            storage_of(&state, &format!("{space}/{name}")).await,
            accepted,
            "{space} {expected}"
        );
    }
}

/// An S3 storage was picked for the space, so no local storage is needed for
/// its private files.
#[tokio::test]
async fn a_private_space_takes_its_own_s3_storage_without_a_local_one() {
    let (_project, state, session) = fixture(private_space::COLD_DEFAULT).await;
    choose(&state, "vault", Some("cold")).await;
    let parts = [
        text_part("space", "vault"),
        text_part("expected_default", "cold"),
        file_part("picked.pdf"),
    ];
    let (status, body) = send(&state, &session, &parts).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        stored(&state, "vault/picked.pdf").await,
        Some(("cold".into(), true))
    );
}

#[tokio::test]
async fn the_first_file_keeps_its_space_storage_for_the_request() {
    let (_project, state, session) = fixture(STORAGES).await;
    choose(&state, "news", Some("archive")).await;
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, Infallible>>(2);
    let first = format!(
        "{}{}--{BOUNDARY}\r\n",
        text_part("space", "news"),
        file_part("first.pdf")
    );
    tx.send(Ok(Bytes::from(first))).await.unwrap();
    let body = Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(rx));
    let app = crate::api::router(state.clone());
    let upload = tokio::spawn(async move { app.oneshot(request(&session, body)).await.unwrap() });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
        while storage_of(&state, "news/first.pdf").await.is_none() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the first file must be stored before the next one is sent");

    choose(&state, "news", Some("frost")).await;
    let second = file_part("second.pdf");
    let second = second.strip_prefix(&format!("--{BOUNDARY}\r\n")).unwrap();
    tx.send(Ok(Bytes::from(format!("{second}--{BOUNDARY}--\r\n"))))
        .await
        .unwrap();
    drop(tx);
    let response = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, upload)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    for name in ["news/first.pdf", "news/second.pdf"] {
        assert_eq!(
            storage_of(&state, name).await.as_deref(),
            Some("archive"),
            "{name}"
        );
    }
}

#[tokio::test]
async fn files_already_uploaded_stay_when_the_space_choice_changes() {
    let (_project, state, session) = fixture(STORAGES).await;
    for (choice, name) in [("archive", "before.pdf"), ("frost", "after.pdf")] {
        choose(&state, "news", Some(choice)).await;
        let parts = [text_part("space", "news"), file_part(name)];
        let (status, body) = send(&state, &session, &parts).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    for (name, storage) in [("news/before.pdf", "archive"), ("news/after.pdf", "frost")] {
        assert_eq!(
            storage_of(&state, name).await.as_deref(),
            Some(storage),
            "{name}"
        );
    }
}

/// Saves a space on one of its two routes, as an instance administrator.
async fn save_space(
    state: &Arc<AppState>,
    admin: &str,
    method: &str,
    uri: &str,
    body: serde_json::Value,
) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header("cookie", format!("sakka_session={admin}"))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let saved = crate::api::router(state.clone()).oneshot(request);
    let saved = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, saved).await;
    let response = saved.expect("the save must end").unwrap();
    let status = response.status();
    let answer = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
    assert_eq!(
        status,
        StatusCode::OK,
        "{method} {uri}: {}",
        String::from_utf8_lossy(&answer)
    );
}

/// An instance administrator who also administers `news`, which a private
/// space requires.
async fn administrator(state: &AppState) -> String {
    let role = sakka_db::users::Role::Admin;
    let (id, session) = create_test_user(&state.pool, "storage-admin", role).await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, id, "news", "space-admin").await;
    session
}

async fn choice_of(state: &AppState, space: &str) -> Option<String> {
    let space = sakka_db::spaces::get(&state.pool, space).await.unwrap();
    space.unwrap().backend_name
}

async fn last_space_audit(state: &AppState) -> Option<String> {
    sqlx::query_scalar(
        "SELECT detail FROM audit_log WHERE action='space.update' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap()
}

const ROUTES: [(&str, &str); 2] = [("PATCH", "/settings/space/news"), ("PUT", "/spaces/news")];

#[tokio::test]
async fn a_space_made_private_leaves_its_s3_storage() {
    for (method, uri) in ROUTES {
        for readable in ["public", "unlisted"] {
            let case = format!("{method} from {readable}");
            let (_project, state, session) = fixture(STORAGES).await;
            let admin = administrator(&state).await;
            sqlx::query("UPDATE spaces SET visibility=$1 WHERE slug='news'")
                .bind(readable)
                .execute(&state.pool)
                .await
                .unwrap();
            choose(&state, "news", Some("frost")).await;
            let parts = [text_part("space", "news"), file_part("old.pdf")];
            let (status, body) = send(&state, &session, &parts).await;
            assert_eq!(status, StatusCode::OK, "{case}: {body}");

            let private = serde_json::json!({"visibility": "private"});
            save_space(&state, &admin, method, uri, private).await;
            assert_eq!(choice_of(&state, "news").await, None, "{case}");
            assert_eq!(
                last_space_audit(&state).await.as_deref(),
                Some("Removed the storage frost, because the space was made private"),
                "{case}"
            );
            let parts = [text_part("space", "news"), file_part("new.pdf")];
            let (status, body) = send(&state, &session, &parts).await;
            assert_eq!(status, StatusCode::OK, "{case}: {body}");
            assert_eq!(
                stored(&state, "news/new.pdf").await,
                Some(("local".into(), true)),
                "{case}"
            );
            assert_eq!(
                storage_of(&state, "news/old.pdf").await.as_deref(),
                Some("frost"),
                "{case}"
            );

            let public = serde_json::json!({"visibility": "public"});
            save_space(&state, &admin, method, uri, public).await;
            assert_eq!(choice_of(&state, "news").await, None, "{case}");
        }
    }
}

#[tokio::test]
async fn a_space_save_that_does_not_make_it_private_on_s3_keeps_the_storage() {
    let private = serde_json::json!({"visibility": "private"});
    for (method, uri) in ROUTES {
        for (before, choice, body) in [
            ("public", "archive", private.clone()),
            ("private", "frost", private.clone()),
            (
                "public",
                "frost",
                serde_json::json!({"visibility": "unlisted"}),
            ),
        ] {
            let case = format!("{method} {before} {choice} {body}");
            let (_project, state, _session) = fixture(STORAGES).await;
            let admin = administrator(&state).await;
            sqlx::query("UPDATE spaces SET visibility=$1 WHERE slug='news'")
                .bind(before)
                .execute(&state.pool)
                .await
                .unwrap();
            choose(&state, "news", Some(choice)).await;
            save_space(&state, &admin, method, uri, body).await;
            assert_eq!(
                choice_of(&state, "news").await.as_deref(),
                Some(choice),
                "{case}"
            );
            assert_eq!(last_space_audit(&state).await, None, "{case}");
        }
    }
}

#[tokio::test]
async fn a_save_that_names_the_s3_storage_keeps_it_for_the_private_space() {
    let (_project, state, session) = fixture(STORAGES).await;
    let admin = administrator(&state).await;
    let body = serde_json::json!({"visibility": "private", "backend_name": "frost"});
    save_space(&state, &admin, "PUT", "/spaces/news", body).await;
    assert_eq!(choice_of(&state, "news").await.as_deref(), Some("frost"));
    let parts = [text_part("space", "news"), file_part("named.pdf")];
    let (status, body) = send(&state, &session, &parts).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        stored(&state, "news/named.pdf").await,
        Some(("frost".into(), true))
    );
}

async fn read_chunk(tx: &tokio::sync::mpsc::Sender<Result<Bytes, Infallible>>, chunk: String) {
    tx.send(Ok(Bytes::from(chunk))).await.unwrap();
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
        while tx.capacity() == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the server must read the upload");
}

/// Uploads two files to `space` and runs `change` while the first arrives.
async fn changed_during_upload(
    state: &Arc<AppState>,
    session: &str,
    space: &str,
    change: impl std::future::Future<Output = ()>,
) -> (StatusCode, String) {
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, Infallible>>(1);
    let app = crate::api::router(state.clone());
    let body = Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(rx));
    let request = request(session, body);
    let upload = tokio::spawn(async move { app.oneshot(request).await.unwrap() });
    let current = file_part("current.pdf");
    let current = current.strip_suffix("\r\n").unwrap();
    read_chunk(&tx, format!("{}{current}", text_part("space", space))).await;
    // Read only after the checks that run before the file arrives.
    read_chunk(&tx, " ".into()).await;
    read_chunk(&tx, " ".into()).await;
    change.await;
    let rest = format!("\r\n{}--{BOUNDARY}--\r\n", file_part("later.pdf"));
    let _ = tx.send(Ok(Bytes::from(rest))).await;
    drop(tx);
    let response = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, upload)
        .await
        .unwrap()
        .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

const CHANGED: &str = "The storage of this space was changed. Upload the file again.";

#[tokio::test]
async fn a_private_upload_is_refused_when_the_space_storage_changed_under_it() {
    let (_project, state, session) = fixture(STORAGES).await;
    choose(&state, "vault", Some("frost")).await;
    let change = choose(&state, "vault", Some("local"));
    let (status, body) = changed_during_upload(&state, &session, "vault", change).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(body.contains(CHANGED), "{body}");
    for name in ["vault/current.pdf", "vault/later.pdf"] {
        assert_eq!(storage_of(&state, name).await, None, "{name}");
    }
}

#[tokio::test]
async fn an_upload_is_refused_when_its_space_turns_private_and_leaves_s3() {
    let (_project, state, session) = fixture(STORAGES).await;
    let admin = administrator(&state).await;
    choose(&state, "news", Some("frost")).await;
    let private = serde_json::json!({"visibility": "private"});
    let change = save_space(&state, &admin, ROUTES[0].0, ROUTES[0].1, private);
    let (status, body) = changed_during_upload(&state, &session, "news", change).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(body.contains(CHANGED), "{body}");
    for name in ["news/current.pdf", "news/later.pdf"] {
        assert_eq!(storage_of(&state, name).await, None, "{name}");
    }
}

#[tokio::test]
async fn a_space_made_private_leaves_a_storage_that_is_not_configured_as_local() {
    for (method, uri) in ROUTES {
        let (project, state, _session) = fixture(STORAGES).await;
        let admin = administrator(&state).await;
        choose(&state, "news", Some("frost")).await;
        // Taken out of the saved settings by hand, and may be put back.
        let without = STORAGES.replace("[media.backends.frost]\ntype = 's3'\n", "");
        save_config(project.path(), &without);
        let private = serde_json::json!({"visibility": "private"});
        save_space(&state, &admin, method, uri, private).await;
        assert_eq!(choice_of(&state, "news").await, None, "{method}");
        assert_eq!(
            last_space_audit(&state).await.as_deref(),
            Some("Removed the storage frost, because the space was made private"),
            "{method}"
        );
    }
}

/// What the settings of `space` say that making it private changes.
async fn private_change(
    state: &Arc<AppState>,
    session: &str,
    space: &str,
) -> (StatusCode, serde_json::Value) {
    let request = Request::get(format!("/settings/space/{space}"))
        .header("cookie", format!("sakka_session={session}"))
        .body(Body::empty())
        .unwrap();
    let read = crate::api::router(state.clone()).oneshot(request);
    let read = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, read).await;
    let response = read.expect("the read must end").unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
    (status, body["private_change"].clone())
}

async fn add_file(state: &AppState, name: &str, storage: &str) {
    let row = sakka_db::media::MediaRow {
        filename: name.into(),
        content_type: "application/pdf".into(),
        size: 1,
        sha256: String::new(),
        uploaded_at: 1,
        uploaded_by: None,
        backend: storage.into(),
        is_private: false,
        probe_json: None,
    };
    sakka_db::media::upsert(&state.pool, &row).await.unwrap();
}

fn changes(leaves_s3: bool, refused: bool, files: i64) -> serde_json::Value {
    serde_json::json!({
        "leaves_s3": leaves_s3, "private_uploads_refused": refused, "s3_files": files,
    })
}

#[tokio::test]
async fn the_space_settings_count_the_files_of_the_space_on_s3() {
    let (_project, state, _session) = fixture(STORAGES).await;
    let admin = administrator(&state).await;
    choose(&state, "news", Some("frost")).await;
    for (name, storage) in [
        ("news/a.pdf", "frost"),
        ("news/folder/b.pdf", "cold"),
        ("news/c.pdf", "local"),
        ("vault/d.pdf", "frost"),
        ("newsroom/e.pdf", "frost"),
        ("f.pdf", "frost"),
    ] {
        add_file(&state, name, storage).await;
    }
    let (status, change) = private_change(&state, &admin, "news").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(change, changes(true, false, 2));

    let private = serde_json::json!({"visibility": "private"});
    save_space(&state, &admin, ROUTES[0].0, ROUTES[0].1, private).await;
    assert_eq!(choice_of(&state, "news").await, None);
    let (_, change) = private_change(&state, &admin, "news").await;
    assert_eq!(change, changes(false, false, 2));
}

#[tokio::test]
async fn the_space_settings_say_where_new_files_of_a_private_space_would_go() {
    let no_local = "
[media]
default_upload_backend = 'cold'
[media.backends.cold]
type = 's3'
[media.backends.frost]
type = 's3'
[media.backends.local]
type = 's3'
";
    for (media, choice, leaves_s3, refused) in [
        (STORAGES, Some("frost"), true, false),
        (STORAGES, Some("archive"), false, false),
        (STORAGES, None, true, false),
        (no_local, Some("frost"), true, true),
        (no_local, None, true, true),
    ] {
        let (_project, state, _session) = fixture(media).await;
        let admin = administrator(&state).await;
        choose(&state, "news", choice).await;
        let (status, change) = private_change(&state, &admin, "news").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(change, changes(leaves_s3, refused, 0), "{media} {choice:?}");
    }
}

#[tokio::test]
async fn only_a_space_administrator_reads_what_making_the_space_private_changes() {
    let (_project, state, writer) = fixture(STORAGES).await;
    let (status, change) = private_change(&state, &writer, "news").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(change, serde_json::Value::Null);

    let role = sakka_db::users::Role::User;
    let (id, session) = create_test_user(&state.pool, "space-keeper", role).await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, id, "news", "space-admin").await;
    let (status, change) = private_change(&state, &session, "news").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(change, changes(true, false, 0));
}

/// Private uploads that name no storage are refused also when the default is
/// a local storage that the running server has not loaded.
#[tokio::test]
async fn the_space_settings_say_private_uploads_are_refused_without_a_loaded_local_default() {
    let media = STORAGES.replace("'cold'", "'archive'");
    for (choice, leaves_s3) in [(Some("frost"), true), (None, false)] {
        let (_project, mut state, _session) = fixture(&media).await;
        Arc::get_mut(&mut state)
            .expect("state not shared yet")
            .media_backends
            .remove("archive");
        let admin = administrator(&state).await;
        choose(&state, "news", choice).await;
        let (status, change) = private_change(&state, &admin, "news").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(change, changes(leaves_s3, true, 0), "{choice:?}");
    }
}
