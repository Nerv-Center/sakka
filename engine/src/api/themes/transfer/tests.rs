use super::*;
use zip::write::SimpleFileOptions;

/// A minimal valid manifest body for a child theme.
const VALID_MANIFEST: &str = "name = \"Imported\"\ninherits = \"vanilla-base\"\n";

/// Build an in-memory zip from `(path, bytes)` pairs, files at the root.
fn make_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let buf = Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(buf);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in files {
        zip.start_file(*name, opts).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// A well-formed package: manifest + a template + a static asset + a script.
fn valid_package() -> Vec<u8> {
    make_zip(&[
        ("theme.toml", VALID_MANIFEST.as_bytes()),
        ("base.html", b"<html><body>{{ content }}</body></html>"),
        ("home.html", b"<html>home</html>"),
        ("static/style.css", b"body{color:red}"),
        ("static/app.js", b"console.log('trusted script runs as-is')"),
        ("partials/header.html", b"<header></header>"),
    ])
}

#[test]
fn import_rejects_false_uncompressed_size_as_bad_archive() {
    let mut bytes = make_zip(&[("theme.toml", VALID_MANIFEST.as_bytes())]);
    let central = bytes.windows(4).position(|b| b == b"PK\x01\x02").unwrap();
    // Both headers claim one byte, while the compressed manifest is longer.
    bytes[22..26].copy_from_slice(&1_u32.to_le_bytes());
    bytes[central + 24..central + 28].copy_from_slice(&1_u32.to_le_bytes());
    let tmp = tempfile::tempdir().unwrap();
    let error = install_theme_from_zip_bytes(&bytes, tmp.path(), "lying-size").unwrap_err();
    assert!(matches!(error, ImportError::BadArchive(_)), "{error:?}");
    assert!(!tmp.path().join("lying-size").exists());
}

// ── Export ──────────────────────────────────────────────────────────

#[test]
fn export_contains_manifest_and_files_skips_dotfiles() {
    let tmp = tempfile::TempDir::new().unwrap();
    let theme = tmp.path().join("mytheme");
    std::fs::create_dir_all(theme.join("static")).unwrap();
    std::fs::create_dir_all(theme.join(".git")).unwrap();
    std::fs::write(theme.join("theme.toml"), VALID_MANIFEST).unwrap();
    std::fs::write(theme.join("base.html"), "<html></html>").unwrap();
    std::fs::write(theme.join("static/style.css"), "body{}").unwrap();
    std::fs::write(theme.join(".DS_Store"), "junk").unwrap();
    std::fs::write(theme.join(".git/HEAD"), "ref: refs/heads/main").unwrap();

    let bytes = export_theme_to_zip_bytes(&theme, None).unwrap();
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();

    let mut names: Vec<String> = (0..archive.len())
        .map(|i| archive.by_index(i).unwrap().name().unwrap().into_owned())
        .collect();
    names.sort();

    assert!(names.contains(&"theme.toml".to_string()));
    assert!(names.contains(&"base.html".to_string()));
    assert!(names.contains(&"static/style.css".to_string()));
    // Dotfiles and dot-directories are excluded.
    assert!(!names.iter().any(|n| n.contains(".DS_Store")));
    assert!(!names.iter().any(|n| n.contains(".git")));
}

// ── Import happy path ───────────────────────────────────────────────

#[test]
fn import_installs_theme_with_intact_contents() {
    let tmp = tempfile::TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    std::fs::create_dir_all(&themes).unwrap();

    let templates = install_theme_from_zip_bytes(&valid_package(), &themes, "imported")
        .unwrap()
        .templates;

    let dir = themes.join("imported");
    assert!(dir.join("theme.toml").is_file());
    assert_eq!(
        std::fs::read_to_string(dir.join("base.html")).unwrap(),
        "<html><body>{{ content }}</body></html>"
    );
    // Script installed verbatim — trusted tier does not strip it.
    assert_eq!(
        std::fs::read_to_string(dir.join("static/app.js")).unwrap(),
        "console.log('trusted script runs as-is')"
    );
    assert!(dir.join("partials/header.html").is_file());

    assert_eq!(
        templates,
        vec!["base.html".to_string(), "home.html".to_string()]
    );

    // Staging dir cleaned up — no leftover .theme-import-tmp children.
    let tmp_base = tmp.path().join(".theme-import-tmp");
    if tmp_base.exists() {
        assert_eq!(std::fs::read_dir(&tmp_base).unwrap().count(), 0);
    }
}

// ── Zip-slip ────────────────────────────────────────────────────────

#[test]
fn import_rejects_zip_slip_dotdot_and_writes_nothing() {
    let tmp = tempfile::TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    std::fs::create_dir_all(&themes).unwrap();

    // A sentinel a successful slip would clobber.
    let sentinel = tmp.path().join("evil.txt");
    std::fs::write(&sentinel, "original").unwrap();

    let evil = make_zip(&[
        ("theme.toml", VALID_MANIFEST.as_bytes()),
        ("../evil.txt", b"PWNED"),
    ]);

    let err = install_theme_from_zip_bytes(&evil, &themes, "slip").unwrap_err();
    assert!(matches!(err, ImportError::BadArchive(_)), "got {err:?}");

    // Nothing escaped, nothing installed.
    assert_eq!(std::fs::read_to_string(&sentinel).unwrap(), "original");
    assert!(!themes.join("slip").exists());
}

#[test]
fn import_rejects_absolute_path_entry() {
    let tmp = tempfile::TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    std::fs::create_dir_all(&themes).unwrap();

    // Forward-slash absolute (Unix) and a drive-letter style (Windows). The
    // crate's enclosed_name rejects both as un-enclosed.
    let evil_unix = make_zip(&[
        ("theme.toml", VALID_MANIFEST.as_bytes()),
        ("/etc/cron.d/pwn", b"* * * * * root id"),
    ]);
    assert!(matches!(
        install_theme_from_zip_bytes(&evil_unix, &themes, "abs1").unwrap_err(),
        ImportError::BadArchive(_)
    ));
    assert!(!themes.join("abs1").exists());

    let evil_win = make_zip(&[
        ("theme.toml", VALID_MANIFEST.as_bytes()),
        ("C:\\Windows\\System32\\evil.dll", b"MZ"),
    ]);
    // On non-Windows hosts a backslash name is a single odd filename rather
    // than a drive path, so it may extract safely inside the root; the
    // contract we assert everywhere is only that nothing escapes and the
    // forward-slash absolute form is always rejected. So just assert no
    // escape happened (the file, if written, is inside the staging/theme).
    let _ = install_theme_from_zip_bytes(&evil_win, &themes, "abs2");
    // Whatever the platform did, nothing was created above `themes`.
    assert!(!tmp.path().join("Windows").exists());
}

// ── Symlink ─────────────────────────────────────────────────────────

#[test]
fn import_rejects_symlink_entry() {
    let tmp = tempfile::TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    std::fs::create_dir_all(&themes).unwrap();

    // Build a zip carrying a real symlink entry. `add_symlink` sets the
    // S_IFLNK mode bits in external_attributes that `is_symlink()` reads —
    // the public `unix_permissions` setter masks with `& 0o777` and so
    // cannot produce a symlink, hence the dedicated API here.
    let buf = Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(buf);
    let plain = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("theme.toml", plain).unwrap();
    zip.write_all(VALID_MANIFEST.as_bytes()).unwrap();
    zip.add_symlink("link", "/etc/passwd", SimpleFileOptions::default())
        .unwrap();
    let bytes = zip.finish().unwrap().into_inner();

    let err = install_theme_from_zip_bytes(&bytes, &themes, "lnk").unwrap_err();
    assert!(matches!(err, ImportError::BadArchive(_)), "got {err:?}");
    assert!(!themes.join("lnk").exists());
}

// ── Size / bomb ─────────────────────────────────────────────────────

#[test]
fn import_rejects_too_many_entries() {
    let tmp = tempfile::TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    std::fs::create_dir_all(&themes).unwrap();

    let buf = Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(buf);
    let opts = SimpleFileOptions::default();
    zip.start_file("theme.toml", opts).unwrap();
    zip.write_all(VALID_MANIFEST.as_bytes()).unwrap();
    for i in 0..(MAX_ENTRIES + 5) {
        zip.start_file(format!("f{i}.txt"), opts).unwrap();
        zip.write_all(b"x").unwrap();
    }
    let bytes = zip.finish().unwrap().into_inner();

    let err = install_theme_from_zip_bytes(&bytes, &themes, "many").unwrap_err();
    assert!(matches!(err, ImportError::BadArchive(_)), "got {err:?}");
    assert!(!themes.join("many").exists());
}

#[test]
fn import_rejects_oversized_uncompressed() {
    let tmp = tempfile::TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    std::fs::create_dir_all(&themes).unwrap();

    // One highly-compressible member larger than the uncompressed cap. Zeroes
    // deflate to almost nothing, so the *compressed* archive stays tiny while
    // the declared/expanded size blows the budget — the zip-bomb shape.
    let big = vec![0u8; (MAX_UNCOMPRESSED_BYTES + 1024) as usize];
    let bytes = make_zip(&[
        ("theme.toml", VALID_MANIFEST.as_bytes()),
        ("static/huge.bin", &big),
    ]);
    // Sanity: the compressed archive itself is small (true bomb).
    assert!(bytes.len() < 1024 * 1024, "bomb should compress small");

    let err = install_theme_from_zip_bytes(&bytes, &themes, "bomb").unwrap_err();
    assert!(matches!(err, ImportError::BadArchive(_)), "got {err:?}");
    assert!(!themes.join("bomb").exists());
}

// ── Manifest validation ─────────────────────────────────────────────

#[test]
fn import_rejects_missing_manifest() {
    let tmp = tempfile::TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    std::fs::create_dir_all(&themes).unwrap();

    let no_manifest = make_zip(&[("base.html", b"<html></html>")]);
    let err = install_theme_from_zip_bytes(&no_manifest, &themes, "nomani").unwrap_err();
    assert!(matches!(err, ImportError::BadArchive(_)), "got {err:?}");
    assert!(!themes.join("nomani").exists());
}

#[test]
fn import_rejects_unknown_manifest_field() {
    let tmp = tempfile::TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    std::fs::create_dir_all(&themes).unwrap();

    // deny_unknown_fields → an unmodeled key is a hard parse error.
    let bad = make_zip(&[(
        "theme.toml",
        b"inherits = \"vanilla-base\"\nbogus_field = true\n",
    )]);
    let err = install_theme_from_zip_bytes(&bad, &themes, "badfield").unwrap_err();
    assert!(matches!(err, ImportError::BadArchive(_)), "got {err:?}");
    assert!(!themes.join("badfield").exists());
}

#[test]
fn import_rejects_malformed_toml() {
    let tmp = tempfile::TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    std::fs::create_dir_all(&themes).unwrap();

    let bad = make_zip(&[("theme.toml", b"this is = = not toml\n")]);
    let err = install_theme_from_zip_bytes(&bad, &themes, "badtoml").unwrap_err();
    assert!(matches!(err, ImportError::BadArchive(_)), "got {err:?}");
    assert!(!themes.join("badtoml").exists());
}

// ── Collision ───────────────────────────────────────────────────────

#[test]
fn import_rejects_existing_slug() {
    let tmp = tempfile::TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    std::fs::create_dir_all(themes.join("taken")).unwrap();
    std::fs::write(themes.join("taken").join("marker"), "keep me").unwrap();

    let err = install_theme_from_zip_bytes(&valid_package(), &themes, "taken").unwrap_err();
    assert!(matches!(err, ImportError::Conflict(_)), "got {err:?}");
    // Existing theme untouched.
    assert_eq!(
        std::fs::read_to_string(themes.join("taken").join("marker")).unwrap(),
        "keep me"
    );
}

#[test]
fn import_rejects_builtin_slug() {
    let tmp = tempfile::TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    std::fs::create_dir_all(&themes).unwrap();

    let builtin = sakka_db::theme_assignments::BUILTIN_THEME;
    let err = install_theme_from_zip_bytes(&valid_package(), &themes, builtin).unwrap_err();
    assert!(matches!(err, ImportError::Conflict(_)), "got {err:?}");
    assert!(!themes.join(builtin).exists());
}

// ── Round-trip ──────────────────────────────────────────────────────

#[test]
fn export_then_import_round_trips() {
    let tmp = tempfile::TempDir::new().unwrap();

    // Author a source theme on disk.
    let src = tmp.path().join("themes").join("source");
    std::fs::create_dir_all(src.join("static/fonts")).unwrap();
    std::fs::create_dir_all(src.join("partials")).unwrap();
    std::fs::write(src.join("theme.toml"), VALID_MANIFEST).unwrap();
    std::fs::write(src.join("base.html"), "<html>{{ body }}</html>").unwrap();
    std::fs::write(src.join("static/style.css"), "body{margin:0}").unwrap();
    std::fs::write(src.join("static/app.js"), "// scripts survive").unwrap();
    std::fs::write(src.join("partials/header.html"), "<header/>").unwrap();

    // Export → import under a fresh slug.
    let zip = export_theme_to_zip_bytes(&src, None).unwrap();
    let themes = tmp.path().join("themes");
    let templates = install_theme_from_zip_bytes(&zip, &themes, "copy")
        .unwrap()
        .templates;
    assert_eq!(templates, vec!["base.html".to_string()]);

    // Every source file is present byte-for-byte in the imported copy.
    let dst = themes.join("copy");
    for rel in [
        "theme.toml",
        "base.html",
        "static/style.css",
        "static/app.js",
        "partials/header.html",
    ] {
        let a = std::fs::read(src.join(rel)).unwrap();
        let b = std::fs::read(dst.join(rel)).unwrap();
        assert_eq!(a, b, "file '{rel}' differs after round-trip");
    }
}

// ── Slug derivation ─────────────────────────────────────────────────

#[test]
fn slug_from_filename_strips_zip_and_path() {
    assert_eq!(slug_from_filename("Cool Theme.zip"), "cool-theme");
    assert_eq!(slug_from_filename("cool.ZIP"), "cool");
    assert_eq!(slug_from_filename("/tmp/evil/../My_Theme.zip"), "my-theme");
    assert_eq!(slug_from_filename("C:\\Users\\x\\theme.zip"), "theme");
    // No extension is fine; slugify still normalizes.
    assert_eq!(slug_from_filename("Plain Name"), "plain-name");
}

// ── Handlers ───────────────────────────────────────────────────────────────

/// A multipart body carrying one file field, as the gallery's Import sends it.
async fn upload(filename: &str, bytes: &[u8]) -> Multipart {
    use axum::extract::FromRequest;
    let boundary = "sakkatheme";
    let head = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: application/zip\r\n\r\n"
    );
    let mut body = head.into_bytes();
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let request = axum::http::Request::builder()
        .method("POST")
        .uri("/themes/import")
        .header(
            "content-type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(axum::body::Body::from(body))
        .unwrap();
    Multipart::from_request(request, &()).await.unwrap()
}

/// An imported theme starts a rebuild without waiting inside the request, but
/// it stays out of public assets until assigned.
#[tokio::test]
async fn import_names_the_rebuild_it_started_without_waiting_for_it() {
    use crate::api::settings::tests_support::admin_auth;
    use crate::api::themes::catalog::tests::{
        finish_build, operator_headers, project_state, serves_stylesheet,
    };

    let tmp = tempfile::TempDir::new().unwrap();
    let state = project_state(tmp.path()).await;
    let package = upload("imported.zip", &valid_package()).await;
    let writer = crate::publication::BuildGeneration::begin(&state.output_dir).unwrap();

    let imported = tokio::time::timeout(
        // The writer stays held until import returns, so an import that waits
        // for the build never finishes. An import measured up to 0.5 s on a
        // loaded machine; 5 s leaves room for a slower CI runner.
        std::time::Duration::from_secs(5),
        import(
            State(state.clone()),
            Extension(admin_auth()),
            operator_headers(&state).await,
            package,
        ),
    )
    .await;
    drop(writer);
    let Json(theme) = imported
        .expect("import must not wait for the build")
        .unwrap();

    assert_eq!(theme.slug, "imported");
    let id = theme.build_id.expect("import names the rebuild it started");
    assert_eq!(
        finish_build(&state, &id).await,
        crate::builder::BuildStatus::Succeeded
    );
    assert!(!serves_stylesheet(&state, "imported"));
}

async fn export_archive(state: &Arc<AppState>, theme: &str) -> Vec<u8> {
    use crate::api::settings::tests_support::admin_auth;
    use crate::api::themes::catalog::tests::operator_headers;
    // The export's audit row names its account, which must exist and hold
    // the operator role when the row is written.
    let headers = operator_headers(state).await;
    let response = export(
        State(state.clone()),
        Extension(admin_auth()),
        headers,
        AxumPath(theme.to_string()),
    )
    .await
    .unwrap()
    .into_response();
    axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap()
        .to_vec()
}

async fn edit_accent(state: &AppState, theme: &str) {
    let accent = serde_json::json!({"color.accent": "#0f766e"});
    sakka_db::theme_configs::set(&state.pool, theme, "default", "tokens", &accent)
        .await
        .unwrap();
}

#[tokio::test]
async fn the_export_carries_the_theme_settings() {
    use crate::api::themes::catalog::tests::project_state;
    let tmp = tempfile::TempDir::new().unwrap();
    let state = project_state(tmp.path()).await;
    edit_accent(&state, "vanilla-base").await;

    let bytes = export_archive(&state, "vanilla-base").await;

    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut settings = String::new();
    archive
        .by_name("theme-settings.json")
        .expect("the export has the theme settings")
        .read_to_string(&mut settings)
        .unwrap();
    assert!(settings.contains("#0f766e"), "{settings}");
}

/// Homepage and per-space rows are this instance's data: they name its
/// spaces, would attach to unrelated spaces elsewhere, and point at media the
/// archive doesn't carry. Only theme-wide rows travel.
#[tokio::test]
async fn the_export_carries_only_theme_wide_settings() {
    use crate::api::themes::catalog::tests::project_state;
    let tmp = tempfile::TempDir::new().unwrap();
    let state = project_state(tmp.path()).await;
    let value = serde_json::json!({"x": "1"});
    for (scope, key) in [
        ("default", "tokens"),
        ("homepage", "tokens"),
        ("space.private-diary", "background"),
        ("component", "cards"),
        ("style", "bg_effects"),
    ] {
        sakka_db::theme_configs::set(&state.pool, "vanilla-base", scope, key, &value)
            .await
            .unwrap();
    }

    let bytes = export_archive(&state, "vanilla-base").await;

    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut file = Vec::new();
    archive
        .by_name("theme-settings.json")
        .unwrap()
        .read_to_end(&mut file)
        .unwrap();
    let scopes: Vec<String> = settings::from_file(&file)
        .unwrap()
        .into_iter()
        .map(|(scope, key, _)| format!("{scope}/{key}"))
        .collect();
    assert_eq!(
        scopes,
        ["component/cards", "default/tokens", "style/bg_effects"]
    );
    assert!(!String::from_utf8_lossy(&file).contains("private-diary"));
}

#[test]
fn import_rejects_homepage_and_space_settings_and_writes_nothing() {
    for scope in ["homepage", "space.example"] {
        let tmp = tempfile::TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        std::fs::create_dir_all(&themes).unwrap();
        let file = format!(
            r#"{{"version": 1, "settings": [{{"scope": "{scope}", "key": "tokens", "config": {{}}}}]}}"#
        );
        let package = make_zip(&[
            ("theme.toml", VALID_MANIFEST.as_bytes()),
            ("theme-settings.json", file.as_bytes()),
        ]);

        let err = install_theme_from_zip_bytes(&package, &themes, "scoped").unwrap_err();

        assert!(
            matches!(err, ImportError::BadArchive(_)),
            "{scope}: {err:?}"
        );
        assert!(!themes.join("scoped").exists());
    }
}

/// A settings entry over the size cap is rejected from its declared size while
/// the archive is extracted: the entry after it, which would fail for another
/// reason, is never reached, so the oversized file is neither written out nor
/// read.
#[test]
fn import_rejects_an_oversized_settings_file_and_writes_nothing() {
    let tmp = tempfile::TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    std::fs::create_dir_all(&themes).unwrap();
    let oversized = vec![b' '; 1024 * 1024 + 1];
    let package = make_zip(&[
        ("theme.toml", VALID_MANIFEST.as_bytes()),
        ("theme-settings.json", &oversized),
        ("../escape.txt", b"rejected for its path, if ever reached"),
    ]);

    let err = install_theme_from_zip_bytes(&package, &themes, "big").unwrap_err();

    match err {
        ImportError::BadArchive(message) => assert!(message.contains("too large"), "{message}"),
        other => panic!("{other:?}"),
    }
    assert!(!themes.join("big").exists());
}

#[tokio::test]
async fn an_export_with_more_settings_than_an_import_accepts_fails_clearly() {
    use crate::api::settings::tests_support::admin_auth;
    use crate::api::themes::catalog::tests::project_state;
    let tmp = tempfile::TempDir::new().unwrap();
    let state = project_state(tmp.path()).await;
    for i in 0..1001 {
        sakka_db::theme_configs::set(
            &state.pool,
            "vanilla-base",
            "component",
            &format!("c{i}"),
            &serde_json::json!({}),
        )
        .await
        .unwrap();
    }

    let error = export(
        State(state.clone()),
        Extension(admin_auth()),
        crate::api::themes::catalog::tests::operator_headers(&state).await,
        AxumPath("vanilla-base".to_string()),
    )
    .await
    .err()
    .expect("the export fails");

    assert_eq!(error.status(), axum::http::StatusCode::CONFLICT);
}

/// The export's row is written in a transaction that rechecks the operator
/// role, so an admin who no longer holds it when the row is written gets
/// 403, no row and no archive.
#[tokio::test]
async fn an_export_without_the_operator_role_writes_no_row() {
    use crate::api::settings::tests_support::admin_auth;
    use crate::api::themes::catalog::tests::project_state;
    let tmp = tempfile::TempDir::new().unwrap();
    let state = project_state(tmp.path()).await;
    // A signed-in admin without the operator role.
    let headers = crate::api::settings_scoped::test_headers_for(&state, admin_auth().id).await;

    let error = export(
        State(state.clone()),
        Extension(admin_auth()),
        headers,
        AxumPath("vanilla-base".to_string()),
    )
    .await
    .err()
    .expect("the export is refused");

    assert_eq!(error.status(), axum::http::StatusCode::FORBIDDEN);
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM audit_log")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);
}

#[tokio::test]
async fn importing_an_export_restores_its_settings() {
    use crate::api::settings::tests_support::admin_auth;
    use crate::api::themes::catalog::tests::project_state;
    let tmp = tempfile::TempDir::new().unwrap();
    let state = project_state(tmp.path()).await;
    edit_accent(&state, "vanilla-base").await;
    let bytes = export_archive(&state, "vanilla-base").await;

    let _ = import(
        State(state.clone()),
        Extension(admin_auth()),
        crate::api::themes::catalog::tests::operator_headers(&state).await,
        upload("restored.zip", &bytes).await,
    )
    .await
    .unwrap();

    let source = sakka_db::theme_configs::get_all(&state.pool, "vanilla-base")
        .await
        .unwrap();
    let restored = sakka_db::theme_configs::get_all(&state.pool, "restored")
        .await
        .unwrap();
    assert_eq!(restored, source);
    assert!(
        !state
            .project_dir
            .join("themes/restored/theme-settings.json")
            .exists(),
        "the settings go to the database, not into the theme folder"
    );
}

#[tokio::test]
async fn import_rejects_a_malformed_settings_file_and_writes_nothing() {
    use crate::api::settings::tests_support::admin_auth;
    use crate::api::themes::catalog::tests::project_state;
    let tmp = tempfile::TempDir::new().unwrap();
    let state = project_state(tmp.path()).await;
    let bad = make_zip(&[
        ("theme.toml", VALID_MANIFEST.as_bytes()),
        (
            "theme-settings.json",
            b"{\"version\": 1, \"settings\": \"oops\"}",
        ),
    ]);

    let error = import(
        State(state.clone()),
        Extension(admin_auth()),
        crate::api::themes::catalog::tests::operator_headers(&state).await,
        upload("badsettings.zip", &bad).await,
    )
    .await
    .expect_err("the import fails");

    assert_eq!(error.status(), axum::http::StatusCode::BAD_REQUEST);
    assert!(!state.project_dir.join("themes/badsettings").exists());
    assert!(
        sakka_db::theme_configs::get_all(&state.pool, "badsettings")
            .await
            .unwrap()
            .is_empty()
    );
}

/// Only the archive root's settings file is the theme's settings; one in a
/// subfolder is an ordinary theme file.
#[test]
fn a_settings_file_in_a_subfolder_is_an_ordinary_file() {
    let tmp = tempfile::TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    std::fs::create_dir_all(&themes).unwrap();
    let package = make_zip(&[
        ("theme.toml", VALID_MANIFEST.as_bytes()),
        ("static/theme-settings.json", b"not settings"),
    ]);

    let installed = install_theme_from_zip_bytes(&package, &themes, "nested").unwrap();

    assert!(installed.settings.is_empty());
    assert_eq!(
        std::fs::read(themes.join("nested/static/theme-settings.json")).unwrap(),
        b"not settings"
    );
}

/// A settings file left in a theme folder (by an importer without settings
/// support) is never exported; the database is the source.
#[test]
fn export_skips_a_stale_settings_file_in_the_theme_folder() {
    let tmp = tempfile::TempDir::new().unwrap();
    let theme = tmp.path().join("mytheme");
    std::fs::create_dir_all(&theme).unwrap();
    std::fs::write(theme.join("theme.toml"), VALID_MANIFEST).unwrap();
    std::fs::write(theme.join("theme-settings.json"), "stale").unwrap();
    let settings_of = |bytes: Vec<u8>| -> Option<String> {
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut file = archive.by_name("theme-settings.json").ok()?;
        let mut text = String::new();
        file.read_to_string(&mut text).unwrap();
        Some(text)
    };

    assert_eq!(
        settings_of(export_theme_to_zip_bytes(&theme, None).unwrap()),
        None
    );

    let rows = vec![(
        "default".to_string(),
        "tokens".to_string(),
        serde_json::json!({"color.accent": "#0f766e"}),
    )];
    let file = settings::to_file(&rows).unwrap();
    let exported = settings_of(export_theme_to_zip_bytes(&theme, Some(&file)).unwrap()).unwrap();
    assert!(
        exported.contains("#0f766e") && !exported.contains("stale"),
        "{exported}"
    );
}

/// When the settings can't be stored, the import fails closed: the installed
/// theme folder is removed again.
#[tokio::test]
async fn an_import_whose_settings_cannot_be_stored_removes_the_theme() {
    use crate::api::settings::tests_support::admin_auth;
    use crate::api::themes::catalog::tests::project_state;
    let tmp = tempfile::TempDir::new().unwrap();
    let state = project_state(tmp.path()).await;
    let package = make_zip(&[
        ("theme.toml", VALID_MANIFEST.as_bytes()),
        (
            "theme-settings.json",
            br#"{"version": 1, "settings": [{"scope": "default", "key": "tokens", "config": {}}]}"#,
        ),
    ]);
    let upload = upload("unstored.zip", &package).await;
    let headers = crate::api::themes::catalog::tests::operator_headers(&state).await;
    sakka_db::test_support::reject_write(&state.pool, "theme_configs", "INSERT").await;

    let result = import(
        State(state.clone()),
        Extension(admin_auth()),
        headers,
        upload,
    )
    .await;

    assert!(result.is_err());
    assert!(!state.project_dir.join("themes/unstored").exists());
}
