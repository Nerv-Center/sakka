//! Making a private space readable can make its private files public in the
//! same save.

use super::*;

const WITH_FILES: &str = "?make_files_public=true";

async fn set_visibility(state: &AppState, space: &str, visibility: &str) {
    sqlx::query("UPDATE spaces SET visibility=$1 WHERE slug=$2")
        .bind(visibility)
        .bind(space)
        .execute(&state.pool)
        .await
        .unwrap();
}

async fn visibility_of(state: &AppState, space: &str) -> String {
    let space = sakka_db::spaces::get(&state.pool, space).await.unwrap();
    space.unwrap().visibility.to_string()
}

async fn is_private(state: &AppState, name: &str) -> bool {
    stored(state, name).await.unwrap().1
}

/// Stores a private file outside the upload request, in any space or none.
async fn add_private(state: &AppState, name: &str) {
    add_file(state, name, "local").await;
    sakka_db::media::set_visibility(&state.pool, name, true)
        .await
        .unwrap();
}

/// What somebody who is not signed in gets for a file.
async fn visit(state: &Arc<AppState>, name: &str) -> StatusCode {
    let site = crate::serve::test_public_site(state.clone());
    let request = Request::get(format!("/media/{name}")).body(Body::empty());
    let visit = site.oneshot(request.unwrap());
    let visit = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, visit).await;
    visit.expect("the visit must end").unwrap().status()
}

async fn try_save(
    state: &Arc<AppState>,
    session: &str,
    method: &str,
    uri: &str,
    body: serde_json::Value,
) -> (StatusCode, String) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header("cookie", format!("sakka_session={session}"))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let saved = crate::api::router(state.clone()).oneshot(request);
    let saved = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, saved).await;
    let response = saved.expect("the save must end").unwrap();
    let status = response.status();
    let answer = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
    (status, String::from_utf8_lossy(&answer).into_owned())
}

/// The number of private files that the settings of `news` name.
async fn private_files(state: &Arc<AppState>, session: &str) -> Option<i64> {
    let (method, uri) = ("GET", "/settings/space/news");
    let (status, body) = try_save(state, session, method, uri, serde_json::Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    left(&body)
}

/// The number of private files in an answer about a space.
fn left(body: &str) -> Option<i64> {
    let body: serde_json::Value = serde_json::from_str(body).unwrap();
    body.get("private_files")
        .map(|files| files.as_i64().unwrap())
}

/// A site administrator without a role in any space.
async fn site_administrator(state: &AppState) -> (i64, String) {
    let role = sakka_db::users::Role::Admin;
    create_test_user(&state.pool, "site-admin", role).await
}

#[tokio::test]
async fn visitors_open_the_files_of_a_space_made_public_when_asked_for() {
    for (method, uri) in ROUTES {
        for visibility in ["public", "unlisted"] {
            for with_files in [false, true] {
                let case = format!("{method} to {visibility}, files: {with_files}");
                let (_project, state, session) = fixture(STORAGES).await;
                let admin = administrator(&state).await;
                set_visibility(&state, "news", "private").await;
                let parts = [text_part("space", "news"), file_part("doc.pdf")];
                let (status, body) = send(&state, &session, &parts).await;
                assert_eq!(status, StatusCode::OK, "{case}: {body}");
                assert_eq!(visit(&state, "news/doc.pdf").await, StatusCode::NOT_FOUND);
                let others = ["vault/a.pdf", "newsroom/b.pdf", "c.pdf"];
                for name in others {
                    add_private(&state, name).await;
                }
                assert_eq!(private_files(&state, &admin).await, Some(1));

                let uri = format!("{uri}{}", if with_files { WITH_FILES } else { "" });
                let body = serde_json::json!({"visibility": visibility});
                let (status, saved) = try_save(&state, &admin, method, &uri, body).await;
                assert_eq!(status, StatusCode::OK, "{case}: {saved}");
                assert_eq!(left(&saved), with_files.then_some(0), "{case}");
                assert_eq!(visibility_of(&state, "news").await, visibility, "{case}");
                let (answer, detail, private) = if with_files {
                    (StatusCode::OK, Some("Made 1 file public"), 0)
                } else {
                    (StatusCode::NOT_FOUND, None, 1)
                };
                assert_eq!(visit(&state, "news/doc.pdf").await, answer, "{case}");
                assert_eq!(last_space_audit(&state).await.as_deref(), detail, "{case}");
                assert_eq!(private_files(&state, &admin).await, Some(private));
                for name in others {
                    assert!(is_private(&state, name).await, "{case}: {name}");
                }
            }
        }
    }
}

/// A site administrator can save every space that is public or unlisted, but
/// switches a file only with a role that writes in its space.
#[tokio::test]
async fn only_a_role_that_writes_in_the_space_makes_its_files_public() {
    use StatusCode as Code;
    for (method, uri) in ROUTES {
        for (role, unlisted, private) in [
            (None, Code::FORBIDDEN, Code::NOT_FOUND),
            (Some("reader"), Code::FORBIDDEN, Code::FORBIDDEN),
            (Some("author"), Code::OK, Code::FORBIDDEN),
            (Some("editor"), Code::OK, Code::FORBIDDEN),
            (Some("space-admin"), Code::OK, Code::OK),
        ] {
            for (before, expected) in [("unlisted", unlisted), ("private", private)] {
                let case = format!("{method} as {role:?}, {before} before");
                let (_project, state, _session) = fixture(STORAGES).await;
                let (id, admin) = site_administrator(&state).await;
                if let Some(role) = role {
                    crate::api::rbac_http_test::grant_space_role(&state.pool, id, "news", role)
                        .await;
                }
                set_visibility(&state, "news", before).await;
                add_private(&state, "news/a.pdf").await;
                if before == "unlisted" {
                    let files = (expected == Code::OK).then_some(1);
                    assert_eq!(private_files(&state, &admin).await, files, "{case}");
                }

                let body = serde_json::json!({"visibility": "public"});
                let asked = format!("{uri}{WITH_FILES}");
                let (status, answer) = try_save(&state, &admin, method, &asked, body).await;
                assert_eq!(status, expected, "{case}: {answer}");
                let saved = expected == Code::OK;
                assert_eq!(is_private(&state, "news/a.pdf").await, !saved, "{case}");
                let after = if saved { "public" } else { before };
                assert_eq!(visibility_of(&state, "news").await, after, "{case}");
            }
        }
    }
}

#[tokio::test]
async fn a_save_that_leaves_the_space_private_does_not_make_its_files_public() {
    for (method, uri) in ROUTES {
        for body in [
            serde_json::json!({"visibility": "private"}),
            serde_json::json!({"name": "Changed"}),
        ] {
            let case = format!("{method} {body}");
            let (_project, state, _session) = fixture(STORAGES).await;
            let admin = administrator(&state).await;
            set_visibility(&state, "news", "private").await;
            add_private(&state, "news/a.pdf").await;
            let uri = format!("{uri}{WITH_FILES}");
            let (status, answer) = try_save(&state, &admin, method, &uri, body).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{case}: {answer}");
            assert!(is_private(&state, "news/a.pdf").await, "{case}");
            let space = sakka_db::spaces::get(&state.pool, "news").await.unwrap();
            assert_ne!(space.unwrap().name, "Changed", "{case}");
        }
    }
}

/// The files of `news`, the columns pending, verified and own_versions_only of
/// their record, and whether they can be made public.
const FILES: [(&str, Option<[bool; 3]>, bool); 7] = [
    ("news/free.pdf", None, true),
    ("news/versions.pdf", Some([false, true, true]), true),
    ("news/earlier.pdf", Some([false, true, false]), false),
    ("news/busy.pdf", Some([true, true, true]), false),
    ("news/stopped.pdf", Some([true, false, true]), false),
    ("news/failed.pdf", Some([false, false, true]), false),
    ("news/2026/other.pdf", None, false),
];

async fn add_files(state: &AppState) {
    for (name, record, _) in FILES {
        add_private(state, name).await;
        let Some([pending, verified, own_versions]) = record else {
            continue;
        };
        sqlx::query(
            "INSERT INTO media_uploads
             (filename, token, pending, verified, retain_authority, own_versions_only)
             VALUES ($1, $1, $2, $3, TRUE, $4)",
        )
        .bind(name)
        .bind(pending)
        .bind(verified)
        .bind(own_versions)
        .execute(&state.pool)
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn a_save_switches_the_files_that_the_same_person_may_switch_one_at_a_time() {
    for (method, uri) in ROUTES {
        let (_project, state, _session) = fixture(STORAGES).await;
        let admin = administrator(&state).await;
        set_visibility(&state, "news", "private").await;
        add_files(&state).await;
        for (name, _, public) in FILES {
            let switch = format!("/media-visibility/{name}");
            let body = serde_json::json!({"is_private": false});
            let (status, answer) = try_save(&state, &admin, "PUT", &switch, body).await;
            assert_eq!(status == StatusCode::OK, public, "{name}: {answer}");
            assert_eq!(is_private(&state, name).await, !public, "{name}");
        }

        let (_project, state, _session) = fixture(STORAGES).await;
        let admin = administrator(&state).await;
        set_visibility(&state, "news", "private").await;
        add_files(&state).await;
        // Not the uploads that failed or ended with the server, which are in no
        // list, or the file in a second folder, which belongs to its uploader.
        assert_eq!(private_files(&state, &admin).await, Some(4));
        let uri = format!("{uri}{WITH_FILES}");
        let body = serde_json::json!({"visibility": "public"});
        let (status, answer) = try_save(&state, &admin, method, &uri, body).await;
        assert_eq!(status, StatusCode::OK, "{method}: {answer}");
        assert_eq!(left(&answer), Some(2), "{method}");
        for (name, _, public) in FILES {
            assert_eq!(is_private(&state, name).await, !public, "{method}: {name}");
        }
        assert_eq!(
            last_space_audit(&state).await.as_deref(),
            Some("Made 2 files public, 2 files stay private")
        );
    }
}
