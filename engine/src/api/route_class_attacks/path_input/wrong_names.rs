//! A name that names nothing or cannot be stored is a mistake in the request:
//! the answer is 400 or 404 with the reason, not a server error.

use super::support::{PUBLIC_SPACE, Site};
use crate::api::rbac_http_test::{create_test_user, grant_space_role};
use axum::http::StatusCode;
use sakka_db::users::Role;
use serde_json::{Value, json};

/// A name longer than a file system stores.
fn too_long() -> String {
    "w".repeat(300)
}

/// Not a font: the upload checks the name before the data.
const NO_FONT: &[u8] = b"no font";

#[tokio::test]
async fn a_firewall_rule_for_no_address_is_refused_with_the_reason() {
    let site = Site::open().await;
    let mut failures = Vec::new();
    for route in ["allowlist", "blocklist", "move-to-allow"] {
        for ip in ["nowhere", "192.0.2.1/33"] {
            let reply = site
                .call(
                    &site.admin,
                    "POST",
                    &format!("/admin/firewall/{route}"),
                    json!({ "ip": ip }),
                )
                .await;
            if reply.status != StatusCode::BAD_REQUEST || !reply.body.contains(ip) {
                failures.push(format!("{route} {ip}: {} {}", reply.status, reply.body));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[tokio::test]
async fn a_theme_name_no_system_can_store_is_refused() {
    let site = Site::open().await;
    site.install_default_theme();
    site.install_theme_copy("mine");
    let long = too_long();
    // Long enough to fail only once the extension is added.
    let nearly = "w".repeat(253);
    let admin = &site.admin;
    let mut failures = Vec::new();
    let mut check = |what: &str, reply: super::support::Reply| {
        if reply.status != StatusCode::BAD_REQUEST {
            failures.push(format!("{what}: {} {}", reply.status, reply.body));
        }
    };
    let theme = json!({ "name": long, "from": "vanilla-base" });
    check("theme", site.call(admin, "POST", "/themes", theme).await);
    for name in [&long, &nearly] {
        let module = json!({ "content": "#let probe = 1\n" });
        let uri = format!("/lib/{name}");
        check("module", site.call(admin, "PUT", &uri, module).await);
    }
    for file in [
        format!("static/{long}.css"),
        "static/con.css".to_owned(),
        // One name on Linux, a folder that is not there on Windows.
        "static/a%5Cb.css".to_owned(),
    ] {
        let uri = format!("/themes/mine/files/{file}");
        let text = json!({ "content": "a{}" });
        check(&file, site.call(admin, "PUT", &uri, text).await);
    }
    let font = format!("{long}.woff2");
    let upload = site.upload(admin, "/themes/mine/fonts", &font, "font/woff2", NO_FONT);
    let upload = upload.await;
    assert!(
        !upload.body.contains("woff2"),
        "the font was refused for its data: {}",
        upload.body
    );
    check("font", upload);
    assert!(failures.is_empty(), "{failures:#?}");
}

/// A theme file saved under a device name before writes refused it stays
/// editable where it can exist.
#[cfg(not(windows))]
#[tokio::test]
async fn a_stored_theme_file_named_after_a_device_can_be_changed() {
    let site = Site::open().await;
    site.install_theme_copy("mine");
    let file = site.project.join("themes/mine/static/aux.css");
    std::fs::write(&file, "a{}").expect("theme file");
    let uri = "/themes/mine/files/static/aux.css";
    let text = json!({ "content": "b{}" });
    let reply = site.call(&site.admin, "PUT", uri, text).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert_eq!(std::fs::read_to_string(file).expect("theme file"), "b{}");
}

/// The status of the first file a batch did not change.
fn failed(body: &str) -> Value {
    serde_json::from_str::<Value>(body).expect("JSON answer")["failed"][0]["status"].clone()
}

/// The session of an admin who may also write in the public space.
async fn media_admin(site: &Site) -> String {
    let pool = &site.state.pool;
    let (id, session) = create_test_user(pool, "pi-media-admin", Role::Admin).await;
    grant_space_role(pool, id, PUBLIC_SPACE, "author").await;
    session
}

#[tokio::test]
async fn a_media_file_that_is_not_there_is_reported_as_missing() {
    let site = Site::open().await;
    let admin = &media_admin(&site).await;
    std::fs::create_dir_all(site.project.join("media")).expect("media folder");
    let nested = format!("{PUBLIC_SPACE}/one/two.png");
    let too_long = format!("{}.png", too_long());
    for (name, status) in [
        ("absent.png", StatusCode::NOT_FOUND),
        (&nested, StatusCode::NOT_FOUND),
        (&too_long, StatusCode::BAD_REQUEST),
    ] {
        let body = json!({ "from": name, "to": "other.png" });
        let moved = site.call(admin, "POST", "/admin/media/move", body).await;
        assert_eq!(moved.status, status, "{name}: {}", moved.body);
    }

    let body = json!({ "from": "absent.png", "to": format!("{PUBLIC_SPACE}/{too_long}") });
    let moved = site.call(admin, "POST", "/admin/media/move", body).await;
    assert_eq!(moved.status, StatusCode::BAD_REQUEST, "{}", moved.body);

    for name in ["absent.png", &nested] {
        let body = json!({ "filenames": [name], "target_space": PUBLIC_SPACE });
        let moved = site
            .call(admin, "POST", "/admin/media/bulk-move", body)
            .await;
        assert_eq!(
            failed(&moved.body),
            404,
            "{name}: {} {}",
            moved.status,
            moved.body
        );
    }

    let body = json!({ "filenames": [nested] });
    let deleted = site
        .call(admin, "POST", "/admin/media/bulk-delete", body)
        .await;
    assert_eq!(
        failed(&deleted.body),
        400,
        "{} {}",
        deleted.status,
        deleted.body
    );
}

/// A media name part of `bytes` bytes.
fn picture(bytes: usize) -> String {
    format!("{}.png", "w".repeat(bytes - ".png".len()))
}

/// The versions of a file have longer names than the file.
#[tokio::test]
async fn a_new_media_name_without_room_for_its_versions_is_refused() {
    let site = Site::open().await;
    let admin = &media_admin(&site).await;
    let long = picture(250);
    let refused = |what: &str, body: &str| {
        assert!(body.contains("Filename is too long"), "{what}: {body}");
    };
    let png = b"\x89PNG\r\n\x1a\n";
    let upload = site.upload(admin, "/media", &long, "image/png", png).await;
    assert_eq!(upload.status, StatusCode::BAD_REQUEST);
    refused("upload", &upload.body);
    let body = json!({ "from": "absent.png", "to": format!("{PUBLIC_SPACE}/{long}") });
    let moved = site.call(admin, "POST", "/admin/media/move", body).await;
    assert_eq!(moved.status, StatusCode::BAD_REQUEST);
    refused("move", &moved.body);
    let body = json!({ "filenames": [long], "target_space": PUBLIC_SPACE });
    let moved = site
        .call(admin, "POST", "/admin/media/bulk-move", body)
        .await;
    assert_eq!(failed(&moved.body), 400);
    refused("bulk move", &moved.body);
}

/// Files stored before new names had to leave room for their versions.
#[tokio::test]
async fn a_media_file_whose_versions_would_have_too_long_names_can_be_deleted() {
    let site = Site::open().await;
    let admin = &site.admin;
    let media = site.project.join("media");
    // Without this folder the versions are absent for another reason.
    std::fs::create_dir_all(media.join(".variants")).expect("versions folder");
    let (one, other) = (picture(250), picture(251));
    for name in [&one, &other] {
        std::fs::write(media.join(name), "x").expect("media file");
    }
    let uri = format!("/media/{one}");
    let deleted = site.call(admin, "DELETE", &uri, Value::Null).await;
    assert_eq!(deleted.status, StatusCode::OK, "{}", deleted.body);
    let body = json!({ "filenames": [other] });
    let deleted = site
        .call(admin, "POST", "/admin/media/bulk-delete", body)
        .await;
    assert_eq!(deleted.status, StatusCode::OK, "{}", deleted.body);
    assert_eq!(failed(&deleted.body), Value::Null, "{}", deleted.body);
    for name in [one, other] {
        assert!(!media.join(name).exists());
    }
}

/// An earlier operation that was cut off leaves the storage that may have the
/// file on record.
#[tokio::test]
async fn refusing_to_delete_a_wrong_media_name_keeps_what_is_on_record_about_it() {
    let site = Site::open().await;
    let admin = &media_admin(&site).await;
    let pool = &site.state.pool;
    let name = format!("{PUBLIC_SPACE}/one/two.png");
    sqlx::query(sakka_db::sq(
        "INSERT INTO media_uploads
             (filename, token, pending, verified, retain_authority, backend)
         VALUES ($1, 'earlier', FALSE, FALSE, TRUE, 'local')",
    ))
    .bind(&name)
    .execute(pool)
    .await
    .expect("record");
    let body = json!({ "filenames": [name] });
    let deleted = site
        .call(admin, "POST", "/admin/media/bulk-delete", body)
        .await;
    assert_eq!(failed(&deleted.body), 400, "{}", deleted.body);
    let record: (String, bool, bool, Option<String>) = sqlx::query_as(sakka_db::sq(
        "SELECT token, pending, verified, backend FROM media_uploads WHERE filename = $1",
    ))
    .bind(&name)
    .fetch_one(pool)
    .await
    .expect("record");
    let backend = Some("local".to_owned());
    assert_eq!(record, ("earlier".to_owned(), false, false, backend));
}

/// A version of a file has no versions, and asking for them is no failure.
#[tokio::test]
async fn a_version_of_a_media_file_can_be_deleted_by_its_own_name() {
    let site = Site::open().await;
    let admin = &media_admin(&site).await;
    let folder = format!("{PUBLIC_SPACE}/.variants");
    let media = site.project.join("media");
    std::fs::create_dir_all(media.join(&folder)).expect("versions folder");
    let names = ["one", "other"].map(|name| format!("{folder}/{name}.png.webp"));
    for name in &names {
        std::fs::write(media.join(name), "x").expect("version");
    }
    let uri = format!("/media/{}", names[0]);
    let deleted = site.call(admin, "DELETE", &uri, Value::Null).await;
    assert_eq!(deleted.status, StatusCode::OK, "{}", deleted.body);
    let body = json!({ "filenames": [names[1]] });
    let deleted = site
        .call(admin, "POST", "/admin/media/bulk-delete", body)
        .await;
    assert_eq!(deleted.status, StatusCode::OK, "{}", deleted.body);
    assert_eq!(failed(&deleted.body), Value::Null, "{}", deleted.body);
    for name in &names {
        assert!(!media.join(name).exists(), "{name}");
    }
}

/// PostgreSQL stores no text with a NUL character and ends the statement with
/// an error, in a lookup too. SQLite looks the name up and finds nothing.
#[tokio::test]
async fn a_nul_character_is_a_mistake_in_the_request() {
    let site = Site::open().await;
    let admin = &site.admin;
    let refused = StatusCode::BAD_REQUEST;
    let on_postgres_or = |sqlite| {
        if cfg!(feature = "postgres") {
            refused
        } else {
            sqlite
        }
    };
    let mut failures = Vec::new();
    for (path, expected) in [
        ("/admin/pages/about%00".to_owned(), refused),
        ("/media-metadata/rb-public/a%00.png".to_owned(), refused),
        // The access check looks up the space before the address is refused.
        (
            format!("/spaces/{PUBLIC_SPACE}%00/posts"),
            on_postgres_or(StatusCode::NOT_FOUND),
        ),
        (
            "/admin/audit/resource?type=post&id=a%00".to_owned(),
            on_postgres_or(StatusCode::OK),
        ),
    ] {
        let reply = site.call(admin, "GET", &path, Value::Null).await;
        let names_the_cause = reply.body.contains("NUL");
        if reply.status != expected || names_the_cause != (expected == refused) {
            failures.push(format!("{path}: {} {}", reply.status, reply.body));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
