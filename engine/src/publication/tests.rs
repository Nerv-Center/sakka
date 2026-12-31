use super::*;

impl BuildGeneration {
    pub(crate) fn publish(self) -> Result<PathBuf> {
        Ok(self.prepare_publication()?.activate()?.cleanup())
    }
}

fn publish(root: &std::path::Path, content: &str) -> std::path::PathBuf {
    let build = BuildGeneration::begin(root).unwrap();
    std::fs::write(build.path().join("index.html"), content).unwrap();
    std::fs::write(build.path().join("404.html"), "not found").unwrap();
    build.publish().unwrap()
}

/// Make `link` lead to the directory `target`.
fn link_directory(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Junction creation needs no developer-mode symlink privilege.
        let plain = |path: &Path| {
            path.to_string_lossy()
                .trim_start_matches(r"\\?\")
                .to_owned()
        };
        let status = std::process::Command::new("cmd")
            .args(["/D", "/C"])
            .raw_arg(format!(
                r#"mklink /J "{}" "{}""#,
                plain(link),
                plain(&std::fs::canonicalize(target).unwrap())
            ))
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "create test junction");
    }
}

#[test]
fn incomplete_build_does_not_replace_active_generation() {
    let tmp = tempfile::tempdir().unwrap();
    let old = publish(tmp.path(), "old");
    let failed = BuildGeneration::begin(tmp.path()).unwrap();
    std::fs::write(failed.path().join("index.html"), "partial").unwrap();
    drop(failed);
    let snapshot = Snapshot::open(tmp.path()).unwrap();
    assert_eq!(snapshot.path(), old);
    assert_eq!(
        std::fs::read_to_string(snapshot.path().join("index.html")).unwrap(),
        "old"
    );
}

#[test]
fn prepared_activation_keeps_recursive_cleanup_outside_the_commit() {
    let tmp = tempfile::tempdir().unwrap();
    let first = publish(tmp.path(), "one");
    publish(tmp.path(), "two");
    let build = BuildGeneration::begin(tmp.path()).unwrap();
    std::fs::write(build.path().join("index.html"), "three").unwrap();
    let prepared = build.prepare_publication().unwrap();
    let published = prepared.activate().unwrap();
    assert_eq!(
        std::fs::read_to_string(
            Snapshot::open(tmp.path())
                .unwrap()
                .path()
                .join("index.html")
        )
        .unwrap(),
        "three"
    );
    let trash = tmp
        .path()
        .join(DIRECTORY)
        .join("trash")
        .join(first.file_name().unwrap());
    assert!(
        trash.join("index.html").is_file(),
        "activation must defer recursive deletion until the database guard is released"
    );
    published.cleanup();
    assert!(!trash.exists());
}

#[test]
fn readers_keep_old_generation_until_response_finishes() {
    let tmp = tempfile::tempdir().unwrap();
    let first = publish(tmp.path(), "one");
    let reader = Snapshot::open(tmp.path()).unwrap();
    publish(tmp.path(), "two");
    publish(tmp.path(), "three");
    assert!(first.is_dir(), "leased output must survive collection");
    assert_eq!(
        std::fs::read_to_string(reader.path().join("index.html")).unwrap(),
        "one"
    );
    drop(reader);
    publish(tmp.path(), "four");
    assert!(
        !first.exists(),
        "unleased obsolete output must be collected"
    );
}

#[test]
fn imports_legacy_output_without_deleting_the_original() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("index.html"), "legacy").unwrap();
    let build = BuildGeneration::begin(tmp.path()).unwrap();
    let snapshot = Snapshot::open(tmp.path()).unwrap();
    assert_ne!(snapshot.path(), tmp.path());
    assert_eq!(
        std::fs::read_to_string(snapshot.path().join("index.html")).unwrap(),
        "legacy"
    );
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("index.html")).unwrap(),
        "legacy"
    );
    drop(build);
}

/// A build that could not start is repeated every minute.
#[test]
fn a_failed_import_of_legacy_output_leaves_one_copy_at_most() {
    let tmp = tempfile::tempdir().unwrap();
    let output = tmp.path().join("public");
    let outside = tmp.path().join("outside");
    std::fs::create_dir_all(&output).unwrap();
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(output.join("index.html"), "legacy").unwrap();
    // The copy stops at a link.
    link_directory(&outside, &output.join("linked"));
    let staging = output.join(".sakka-public/staging");
    let mut copies = Vec::new();
    for _ in 0..3 {
        assert!(BuildGeneration::begin(&output).is_err());
        copies.push(std::fs::read_dir(&staging).unwrap().count());
    }
    // Unlink the fixture before its tempfile is recursively removed.
    #[cfg(windows)]
    std::fs::remove_dir(output.join("linked")).unwrap();
    #[cfg(unix)]
    std::fs::remove_file(output.join("linked")).unwrap();
    assert_eq!(copies, [1, 1, 1]);
    BuildGeneration::begin(&output).unwrap();
}

#[test]
fn corrupt_pointer_never_becomes_a_filesystem_path() {
    let tmp = tempfile::tempdir().unwrap();
    publish(tmp.path(), "old");
    let pointer = tmp.path().join(".sakka-public/current.json");
    for invalid in [
        r#"{"version":1,"current":"../outside","previous":null}"#,
        r#"{"version":999,"current":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","previous":null}"#,
        "{",
    ] {
        std::fs::write(&pointer, invalid).unwrap();
        assert!(Snapshot::open(tmp.path()).is_err());
        assert!(BuildGeneration::begin(tmp.path()).is_err());
    }
}

#[test]
fn next_build_removes_abandoned_stages_but_not_unknown_directories() {
    let tmp = tempfile::tempdir().unwrap();
    let abandoned = BuildGeneration::begin(tmp.path()).unwrap();
    let path = abandoned.path().to_owned();
    drop(abandoned);
    let unknown = tmp.path().join(".sakka-public/staging/operator-notes");
    std::fs::create_dir_all(&unknown).unwrap();
    let _next = BuildGeneration::begin(tmp.path()).unwrap();
    assert!(!path.exists());
    assert!(unknown.exists());
}

#[test]
fn missing_index_cannot_publish() {
    let tmp = tempfile::tempdir().unwrap();
    let old = publish(tmp.path(), "old");
    let build = BuildGeneration::begin(tmp.path()).unwrap();
    assert!(build.publish().is_err());
    assert_eq!(Snapshot::open(tmp.path()).unwrap().path(), old);
}

#[test]
fn concurrent_readers_only_observe_complete_outputs() {
    let tmp = tempfile::tempdir().unwrap();
    publish(tmp.path(), "initial");
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..60 {
                    let snapshot = Snapshot::open(tmp.path()).unwrap();
                    let value =
                        std::fs::read_to_string(snapshot.path().join("index.html")).unwrap();
                    assert!(value == "initial" || value.starts_with("generation-"));
                    assert!(snapshot.path().join("404.html").is_file());
                }
            });
        }
        for i in 0..12 {
            publish(tmp.path(), &format!("generation-{i}"));
        }
    });
}

#[cfg(feature = "serve")]
#[tokio::test]
async fn static_response_holds_lease_until_its_body_is_dropped() {
    let tmp = tempfile::tempdir().unwrap();
    let first = publish(tmp.path(), "one");
    let response = serve(
        tmp.path().to_owned(),
        axum::http::Request::builder()
            .uri("/")
            .body(axum::body::Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    publish(tmp.path(), "two");
    publish(tmp.path(), "three");
    assert!(first.exists());
    let body = axum::body::to_bytes(response.into_body(), 1024)
        .await
        .unwrap();
    assert_eq!(body.as_ref(), b"one");
    publish(tmp.path(), "four");
    assert!(!first.exists());
}

#[cfg(feature = "serve")]
#[tokio::test]
async fn serves_compressed_assets_and_404_without_exposing_store() {
    use axum::http::{Request, StatusCode, header};
    let tmp = tempfile::tempdir().unwrap();
    let build = BuildGeneration::begin(tmp.path()).unwrap();
    std::fs::write(build.path().join("index.html"), "hello").unwrap();
    std::fs::write(build.path().join("404.html"), "missing").unwrap();
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    std::io::Write::write_all(&mut encoder, b"hello").unwrap();
    let compressed = encoder.finish().unwrap();
    std::fs::write(build.path().join("index.html.gz"), &compressed).unwrap();
    build.publish().unwrap();
    let request = Request::builder()
        .uri("/")
        .header(header::ACCEPT_ENCODING, "gzip")
        .body(axum::body::Body::empty())
        .unwrap();
    let response = serve(tmp.path().to_owned(), request).await;
    assert_eq!(response.headers()[header::CONTENT_ENCODING], "gzip");
    assert_eq!(
        axum::body::to_bytes(response.into_body(), 1024)
            .await
            .unwrap()
            .as_ref(),
        compressed.as_slice()
    );
    for uri in [
        "/absent",
        "/.sakka-public/current.json",
        "/%2e%2e/current.json",
        "/%2esakka-public/current.json",
    ] {
        let response = serve(
            tmp.path().to_owned(),
            Request::builder()
                .uri(uri)
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{uri}");
        assert!(
            !String::from_utf8_lossy(
                &axum::body::to_bytes(response.into_body(), 1024)
                    .await
                    .unwrap()
            )
            .contains("current")
        );
    }
}

#[cfg(feature = "serve")]
#[tokio::test]
async fn an_address_too_long_for_a_file_gets_the_404_page() {
    use axum::http::{Request, StatusCode, header};
    let tmp = tempfile::tempdir().unwrap();
    let build = BuildGeneration::begin(tmp.path()).unwrap();
    std::fs::write(build.path().join("index.html"), "hello").unwrap();
    std::fs::write(build.path().join("404.html"), "missing").unwrap();
    let kept = "w".repeat(240);
    let longest = "l".repeat(255);
    for name in [&kept, &longest] {
        std::fs::write(build.path().join(name), "a long name").unwrap();
    }
    let folder = "f".repeat(150);
    std::fs::create_dir(build.path().join(&folder)).unwrap();
    std::fs::write(build.path().join(&folder).join(&folder), "a long name").unwrap();
    build.publish().unwrap();
    let get_as = async |uri: String, encoding: &str| {
        let request = Request::builder()
            .uri(uri)
            .header(header::ACCEPT_ENCODING, encoding)
            .body(axum::body::Body::empty())
            .unwrap();
        let response = serve(tmp.path().to_owned(), request).await;
        let status = response.status();
        let body = axum::body::to_bytes(response.into_body(), 1024)
            .await
            .unwrap();
        (status, String::from_utf8_lossy(&body).into_owned())
    };
    let get = async |uri: String| get_as(uri, "br").await;
    let missing = (StatusCode::NOT_FOUND, "missing".to_owned());
    for uri in [
        format!("/blogs/{}/feed.xml", "w".repeat(300)),
        // The compressed copy has the longer name.
        format!("/{}", "w".repeat(254)),
        format!("/{}", "%C3%A9".repeat(150)),
        // Each part can be a name, but the whole is longer than a path.
        format!("/{}", "w".repeat(200)).repeat(30),
    ] {
        assert_eq!(get(uri.clone()).await, missing, "{uri}");
    }
    let found = (StatusCode::OK, "a long name".to_owned());
    assert_eq!(get(format!("/{kept}")).await, found);
    assert_eq!(get(format!("/{}", "%77".repeat(240))).await, found);
    assert_eq!(get(format!("/{folder}%2F{folder}")).await, found);
    assert_eq!(get_as(format!("/{longest}"), "identity").await, found);
}

#[cfg(feature = "serve")]
#[tokio::test]
async fn old_publication_cannot_serve_unassigned_theme_assets() {
    use axum::http::{Request, StatusCode};
    let tmp = tempfile::tempdir().unwrap();
    let build = BuildGeneration::begin(tmp.path()).unwrap();
    std::fs::write(build.path().join("index.html"), "hello").unwrap();
    std::fs::write(build.path().join("404.html"), "missing").unwrap();
    for theme in ["used", "unused"] {
        let dir = build.path().join("static/themes").join(theme);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("style.css"), theme).unwrap();
    }
    std::fs::write(
        build.path().join("published-themes.json"),
        serde_json::to_vec(&vec!["used"]).unwrap(),
    )
    .unwrap();
    build.publish().unwrap();

    let response = serve(
        tmp.path().to_owned(),
        Request::builder()
            .uri("/static/themes/used/style.css")
            .body(axum::body::Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    for uri in [
        "/static/themes/unused/style.css",
        "/static/%74hemes/unused/style.css",
        "/static/./themes/unused/style.css",
    ] {
        let response = serve(
            tmp.path().to_owned(),
            Request::builder()
                .uri(uri)
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{uri}");
    }

    // A generation made by an older build has no visibility manifest.
    // Treat it as unknown rather than continuing to publish every theme.
    let old = BuildGeneration::begin(tmp.path()).unwrap();
    std::fs::write(old.path().join("index.html"), "hello").unwrap();
    std::fs::write(old.path().join("404.html"), "missing").unwrap();
    let dir = old.path().join("static/themes/used");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("style.css"), "used").unwrap();
    old.publish().unwrap();
    let response = serve(
        tmp.path().to_owned(),
        Request::builder()
            .uri("/static/themes/used/style.css")
            .body(axum::body::Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[test]
fn failed_pointer_replacement_does_not_displace_old_manifest() {
    let tmp = tempfile::tempdir().unwrap();
    let old = publish(tmp.path(), "old");
    let build = BuildGeneration::begin(tmp.path()).unwrap();
    std::fs::write(build.path().join("index.html"), "new").unwrap();
    // Deny replacing the pointer while preserving the old bytes for inspection.
    let pointer = tmp.path().join(".sakka-public/current.json");
    let previous_bytes = std::fs::read(&pointer).unwrap();
    std::fs::remove_file(&pointer).unwrap();
    std::fs::create_dir(&pointer).unwrap();
    assert!(build.publish().is_err());
    assert_eq!(
        std::fs::read_to_string(old.join("index.html")).unwrap(),
        "old"
    );
    std::fs::remove_dir(&pointer).unwrap();
    std::fs::write(&pointer, previous_bytes).unwrap();
    assert_eq!(Snapshot::open(tmp.path()).unwrap().path(), old);
}

#[test]
fn unreferenced_generation_from_interrupted_publish_is_collected() {
    let tmp = tempfile::tempdir().unwrap();
    publish(tmp.path(), "old");
    let orphan = tmp
        .path()
        .join(".sakka-public/generations/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    std::fs::create_dir(&orphan).unwrap();
    std::fs::write(orphan.join("index.html"), "unpublished").unwrap();
    let _build = BuildGeneration::begin(tmp.path()).unwrap();
    assert!(
        !orphan.exists(),
        "interrupted pointer swaps must not accumulate complete generations"
    );
}

#[cfg(windows)]
#[test]
fn denied_pointer_replacement_retains_old_site_and_recovers() {
    use std::os::windows::fs::OpenOptionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let old = publish(tmp.path(), "old");
    let build = BuildGeneration::begin(tmp.path()).unwrap();
    std::fs::write(build.path().join("index.html"), "new").unwrap();
    let pointer = tmp.path().join(".sakka-public/current.json");
    let locked = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(3)
        .open(&pointer)
        .unwrap();
    assert!(
        build.publish().is_err(),
        "Windows replacement should fail while delete-sharing is denied"
    );
    assert_eq!(Snapshot::open(tmp.path()).unwrap().path(), old);
    drop(locked);
    publish(tmp.path(), "recovered");
    assert_eq!(
        std::fs::read_to_string(
            Snapshot::open(tmp.path())
                .unwrap()
                .path()
                .join("index.html")
        )
        .unwrap(),
        "recovered"
    );
}

#[test]
fn long_lived_reader_does_not_block_a_later_build() {
    let tmp = tempfile::tempdir().unwrap();
    let first = publish(tmp.path(), "one");
    let reader = Snapshot::open(tmp.path()).unwrap();
    publish(tmp.path(), "two");
    publish(tmp.path(), "three");
    publish(tmp.path(), "four");
    assert!(
        first.exists(),
        "active reader retains an obsolete generation"
    );
    assert_eq!(
        std::fs::read_to_string(reader.path().join("index.html")).unwrap(),
        "one"
    );
    drop(reader);
    publish(tmp.path(), "five");
    assert!(!first.exists());
}

#[test]
fn linked_assets_cannot_be_published() {
    let tmp = tempfile::tempdir().unwrap();
    let output = tmp.path().join("public");
    let old = publish(&output, "old");
    let outside = tmp.path().join("private");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("secret.txt"), "private value").unwrap();
    let build = BuildGeneration::begin(&output).unwrap();
    std::fs::write(build.path().join("index.html"), "new").unwrap();
    let stage = build.path().to_owned();
    link_directory(&outside, &stage.join("assets"));
    let result = build.publish();
    // Unlink the fixture before its tempfile is recursively removed.
    #[cfg(windows)]
    std::fs::remove_dir(result.as_ref().unwrap_or(&stage).join("assets")).ok();
    #[cfg(unix)]
    std::fs::remove_file(result.as_ref().unwrap_or(&stage).join("assets")).ok();
    assert!(
        result.is_err(),
        "a staged link must not expose files outside the generation"
    );
    assert_eq!(Snapshot::open(&output).unwrap().path(), old);
    assert_eq!(
        std::fs::read_to_string(outside.join("secret.txt")).unwrap(),
        "private value"
    );
}

#[cfg(unix)]
#[test]
fn linked_index_cannot_be_published() {
    let tmp = tempfile::tempdir().unwrap();
    let outside = tmp.path().join("private.html");
    std::fs::write(&outside, "private").unwrap();
    let output = tmp.path().join("public");
    let old = publish(&output, "old");
    let build = BuildGeneration::begin(&output).unwrap();
    let link = build.path().join("index.html");
    std::os::unix::fs::symlink(outside, &link).unwrap();
    let result = build.publish();
    std::fs::remove_file(
        result
            .as_ref()
            .map(|p| p.join("index.html"))
            .unwrap_or(link),
    )
    .ok();
    assert!(result.is_err());
    assert_eq!(Snapshot::open(&output).unwrap().path(), old);
}

#[test]
fn interrupted_initialization_recovers_without_adopting_unknown_files() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join(".sakka-public");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("writer.lock"), "").unwrap();
    std::fs::write(root.join("format.tmp"), "sakka-pub").unwrap();
    let build = BuildGeneration::begin(tmp.path()).expect("recover interrupted marker write");
    assert_eq!(
        std::fs::read(root.join("format")).unwrap(),
        b"sakka-public-v1\n"
    );
    assert!(!root.join("format.tmp").exists());
    drop(build);

    let unknown = tempfile::tempdir().unwrap();
    let root = unknown.path().join(".sakka-public");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("format.tmp"), "operator data").unwrap();
    assert!(BuildGeneration::begin(unknown.path()).is_err());
    assert_eq!(
        std::fs::read_to_string(root.join("format.tmp")).unwrap(),
        "operator data"
    );
}

#[test]
fn interrupted_manifest_temporary_is_reclaimed() {
    let tmp = tempfile::tempdir().unwrap();
    publish(tmp.path(), "old");
    let file = tmp
        .path()
        .join(".sakka-public/current-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.tmp");
    std::fs::write(&file, "partial").unwrap();
    let _build = BuildGeneration::begin(tmp.path()).unwrap();
    assert!(!file.exists());
}

#[test]
fn interrupted_retirement_reclaims_orphan_lease() {
    let tmp = tempfile::tempdir().unwrap();
    publish(tmp.path(), "old");
    let id = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let root = tmp.path().join(".sakka-public");
    let lease = root.join("leases").join(id);
    std::fs::write(&lease, "").unwrap();
    std::fs::create_dir(root.join("trash").join(id)).unwrap();
    let _build = BuildGeneration::begin(tmp.path()).unwrap();
    assert!(!lease.exists());
    assert!(!root.join("trash").join(id).exists());
}

#[test]
fn hard_linked_files_cannot_mutate_a_published_generation() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("mutable-source.txt");
    std::fs::write(&source, "before").unwrap();
    let output = tmp.path().join("public");
    let old = publish(&output, "old");
    let build = BuildGeneration::begin(&output).unwrap();
    std::fs::write(build.path().join("index.html"), "new").unwrap();
    std::fs::hard_link(&source, build.path().join("asset.txt")).unwrap();
    assert!(
        build.publish().is_err(),
        "shared file identity violates immutable output"
    );
    std::fs::write(&source, "after").unwrap();
    assert_eq!(Snapshot::open(&output).unwrap().path(), old);
}
