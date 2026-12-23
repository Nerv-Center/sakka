//! Private uploads that name no storage stay off S3.

use super::*;
use crate::api::media::destination::lease::DestinationLease;
use crate::api::rbac_http_test::{grant_space_role, seed_space};
use crate::api::write_after_revocation::check_points::{count, pause_at};

pub(super) const COLD_DEFAULT: &str = "
[media]
default_upload_backend = 'cold'
[media.backends.cold]
type = 's3'
";

/// A running server with `media` loaded, a private space `vault` and a public
/// space `news`, both writable by the returned session.
pub(super) async fn fixture(media: &str) -> (tempfile::TempDir, Arc<AppState>, String) {
    let project = tempfile::tempdir().unwrap();
    let mut state = make_state(project.path()).await;
    let config = save_config(project.path(), media);
    start_storage(Arc::get_mut(&mut state).unwrap(), &config);
    let (id, session) =
        create_test_user(&state.pool, "vault-author", sakka_db::users::Role::User).await;
    for (space, visibility) in [("vault", "private"), ("news", "public")] {
        seed_space(&state.pool, project.path(), space, visibility).await;
        grant_space_role(&state.pool, id, space, "author").await;
    }
    sakka_db::settings::set(
        &state.pool,
        sakka_db::settings::MEDIA_UPLOAD_FREE_SPACE_FLOOR_BYTES,
        "0",
    )
    .await
    .unwrap();
    (project, state, session)
}

async fn send(state: &Arc<AppState>, session: &str, parts: &[String]) -> (StatusCode, String) {
    let body = format!("{}--{BOUNDARY}--\r\n", parts.concat());
    let response = crate::api::router(state.clone())
        .oneshot(request(session, Body::from(body)))
        .await
        .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

pub(super) async fn stored(state: &AppState, name: &str) -> Option<(String, bool)> {
    sakka_db::media::find(&state.pool, name)
        .await
        .unwrap()
        .map(|row| (row.backend, row.is_private))
}

#[tokio::test]
async fn a_private_upload_takes_local_storage_when_the_default_is_s3() {
    let local_and_archive = format!("{COLD_DEFAULT}{BOTH_BACKENDS}");
    let two_others = format!(
        "{COLD_DEFAULT}[media.backends.zeta]\ntype = 'local'\n\
         [media.backends.disk]\ntype = 'local'\n"
    );
    let s3_named_local = "[media.backends.local]\ntype = 's3'\n\
                          [media.backends.disk]\ntype = 'local'\n";
    let local_default = "[media]\ndefault_upload_backend = 'archive'\n\
                         [media.backends.local]\ntype = 'local'\n\
                         [media.backends.archive]\ntype = 'local'\n";
    for (media, private, public) in [
        (local_and_archive.as_str(), "local", "cold"),
        (two_others.as_str(), "disk", "cold"),
        (s3_named_local, "disk", "local"),
        (local_default, "archive", "archive"),
    ] {
        let (_project, state, session) = fixture(media).await;
        let (status, body) = send(
            &state,
            &session,
            &[
                text_part("space", "vault"),
                file_part("private.pdf"),
                text_part("space", "news"),
                file_part("public.pdf"),
            ],
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{media}: {body}");
        assert_eq!(
            stored(&state, "vault/private.pdf").await,
            Some((private.into(), true)),
            "{media}"
        );
        assert_eq!(
            stored(&state, "news/public.pdf").await,
            Some((public.into(), false)),
            "{media}"
        );
    }
}

#[tokio::test]
async fn a_private_upload_without_local_storage_needs_an_explicit_choice() {
    let (_project, state, session) = fixture(COLD_DEFAULT).await;
    for expected in [None, Some("cold")] {
        let mut parts = vec![text_part("space", "vault")];
        parts.extend(expected.map(|name| text_part("expected_default", name)));
        parts.push(file_part("refused.pdf"));
        let (status, body) = send(&state, &session, &parts).await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert!(
            body.contains("Private spaces need local storage."),
            "{body}"
        );
        assert_eq!(stored(&state, "vault/refused.pdf").await, None);
    }

    let (status, body) = send(
        &state,
        &session,
        &[
            text_part("space", "vault"),
            text_part("backend", "cold"),
            file_part("chosen.pdf"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        stored(&state, "vault/chosen.pdf").await,
        Some(("cold".into(), true))
    );
    let (status, body) = send(&state, &session, &[file_part("shared.pdf")]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        stored(&state, "shared.pdf").await,
        Some(("cold".into(), false))
    );
}

#[tokio::test]
async fn the_expected_default_of_a_private_upload_is_its_private_storage() {
    let media = format!("{COLD_DEFAULT}{BOTH_BACKENDS}");
    let (_project, state, session) = fixture(&media).await;
    for (space, expected, status) in [
        ("vault", "local", StatusCode::OK),
        ("vault", "cold", StatusCode::CONFLICT),
        ("news", "cold", StatusCode::OK),
        ("news", "local", StatusCode::CONFLICT),
    ] {
        let name = format!("expects-{expected}.pdf");
        let (actual, body) = send(
            &state,
            &session,
            &[
                text_part("space", space),
                text_part("expected_default", expected),
                file_part(&name),
            ],
        )
        .await;
        assert_eq!(actual, status, "{space} {expected}: {body}");
        let backend = stored(&state, &format!("{space}/{name}"))
            .await
            .map(|(backend, _)| backend);
        let accepted = (status == StatusCode::OK).then(|| expected.to_owned());
        assert_eq!(backend, accepted, "{space} {expected}");
    }
}

#[tokio::test]
async fn a_private_upload_locks_the_storage_it_uses() {
    let media = format!("{COLD_DEFAULT}{BOTH_BACKENDS}");
    let (project, state, session) = fixture(&media).await;
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(2);
    let first = format!(
        "{}{}--{BOUNDARY}\r\n",
        text_part("space", "vault"),
        file_part("first.pdf")
    );
    tx.send(Ok(Bytes::from(first))).await.unwrap();
    let body = Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(rx));
    let app = crate::api::router(state.clone());
    let upload = tokio::spawn(async move { app.oneshot(request(&session, body)).await.unwrap() });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
        while stored(&state, "vault/first.pdf").await.is_none() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the first file is stored while the request is open");

    let refused = DestinationLease::exclusive(project.path(), "local").await;
    assert_eq!(refused.unwrap_err().status(), StatusCode::CONFLICT);
    assert!(
        DestinationLease::exclusive(project.path(), "cold")
            .await
            .is_ok()
    );
    drop(tx);
    upload.await.unwrap();
}

#[tokio::test]
async fn an_upload_fails_when_its_space_cannot_be_read() {
    let media = format!("{COLD_DEFAULT}{BOTH_BACKENDS}");
    let (_project, state, session) = fixture(&media).await;
    // Uploading the same file twice stores nothing the second time, so the last
    // write check of that upload is the one after the file has arrived.
    const CHECK: &str = "request_policy::require_space_write";
    let known = [text_part("space", "vault"), file_part("known.pdf")];
    assert_eq!(send(&state, &session, &known).await.0, StatusCode::OK);
    let counted = count("vault-author");
    assert_eq!(send(&state, &session, &known).await.0, StatusCode::OK);
    let last = counted.hits().iter().rposition(|hit| *hit == CHECK);
    drop(counted);
    let (armed, pause) = pause_at("vault-author", last.expect("a write check"));
    let upload = tokio::spawn({
        let state = state.clone();
        async move {
            let parts = [text_part("space", "vault"), file_part("unknown.pdf")];
            send(&state, &session, &parts).await
        }
    });
    let (_, label) = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, pause.started)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(label, CHECK);
    sqlx::query("ALTER TABLE spaces RENAME COLUMN card_animation TO unreadable")
        .execute(&state.pool)
        .await
        .unwrap();
    pause.resume.send(()).unwrap();
    let (status, body) = upload.await.unwrap();
    drop(armed);
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    assert_eq!(stored(&state, "vault/unknown.pdf").await, None);
}
