use super::*;

#[test]
fn resolved_backends_from_legacy_local() {
    let config = MediaConfig::default();
    let resolved = config.resolved_backends();
    assert_eq!(resolved.len(), 1);
    let local = resolved.get("local").expect("should have 'local'");
    assert_eq!(local.backend_type, "local");
}

#[test]
fn resolved_backends_from_legacy_s3() {
    let config = MediaConfig {
        backend: "s3".into(),
        endpoint: Some("https://s3.example.com".into()),
        bucket: Some("bucket".into()),
        public_url: Some("https://cdn.example.com".into()),
        ..MediaConfig::default()
    };
    let resolved = config.resolved_backends();
    assert_eq!(resolved.len(), 1);
    let s3 = resolved.get("s3").expect("should have 's3'");
    assert_eq!(s3.backend_type, "s3");
    assert_eq!(s3.endpoint.as_deref(), Some("https://s3.example.com"));
}

#[test]
fn resolved_backends_from_named_map() {
    let mut backends = HashMap::new();
    backends.insert(
        "local".to_string(),
        BackendConfig {
            backend_type: "local".into(),
            endpoint: None,
            bucket: None,
            region: None,
            access_key: None,
            secret_key: None,
            public_url: None,
            path_style: false,
        },
    );
    backends.insert(
        "wasabi".to_string(),
        BackendConfig {
            backend_type: "s3".into(),
            endpoint: Some("https://s3.wasabi.com".into()),
            bucket: Some("mybucket".into()),
            region: Some("us-east-1".into()),
            access_key: None,
            secret_key: None,
            public_url: Some("https://cdn.wasabi.com".into()),
            path_style: false,
        },
    );
    let config = MediaConfig {
        backends,
        ..MediaConfig::default()
    };
    let resolved = config.resolved_backends();
    assert_eq!(resolved.len(), 2);
    assert!(resolved.contains_key("local"));
    assert!(resolved.contains_key("wasabi"));
}

#[test]
fn default_backend_name_prefers_local() {
    let mut backends = HashMap::new();
    backends.insert(
        "wasabi".to_string(),
        BackendConfig {
            backend_type: "s3".into(),
            endpoint: None,
            bucket: None,
            region: None,
            access_key: None,
            secret_key: None,
            public_url: None,
            path_style: false,
        },
    );
    backends.insert(
        "local".to_string(),
        BackendConfig {
            backend_type: "local".into(),
            endpoint: None,
            bucket: None,
            region: None,
            access_key: None,
            secret_key: None,
            public_url: None,
            path_style: false,
        },
    );
    let config = MediaConfig {
        backends,
        ..MediaConfig::default()
    };
    assert_eq!(config.default_backend_name(), "local");
}

#[test]
fn default_backend_name_falls_back_alphabetically() {
    let mut backends = HashMap::new();
    backends.insert(
        "wasabi".to_string(),
        BackendConfig {
            backend_type: "s3".into(),
            endpoint: None,
            bucket: None,
            region: None,
            access_key: None,
            secret_key: None,
            public_url: None,
            path_style: false,
        },
    );
    backends.insert(
        "archive".to_string(),
        BackendConfig {
            backend_type: "s3".into(),
            endpoint: None,
            bucket: None,
            region: None,
            access_key: None,
            secret_key: None,
            public_url: None,
            path_style: false,
        },
    );
    let config = MediaConfig {
        backends,
        ..MediaConfig::default()
    };
    assert_eq!(config.default_backend_name(), "archive");
}

#[test]
fn backend_base_url_local() {
    let config = MediaConfig::default();
    assert_eq!(config.base_url(), "/media");
    assert_eq!(config.backend_base_url("local"), "/media");
}

#[test]
fn backend_base_url_s3() {
    let mut backends = HashMap::new();
    backends.insert(
        "cdn".to_string(),
        BackendConfig {
            backend_type: "s3".into(),
            endpoint: None,
            bucket: None,
            region: None,
            access_key: None,
            secret_key: None,
            public_url: Some("https://cdn.example.com/".into()),
            path_style: false,
        },
    );
    let config = MediaConfig {
        backends,
        ..MediaConfig::default()
    };
    assert_eq!(config.backend_base_url("cdn"), "https://cdn.example.com");
}

#[test]
fn toml_round_trip_with_backends() {
    let toml_str = r#"
title = "Test Site"
base_url = "http://localhost:8080"

[media.backends.local]
type = "local"

[media.backends.wasabi]
type = "s3"
endpoint = "https://s3.wasabi.com"
bucket = "mybucket"
region = "us-east-1"
public_url = "https://cdn.wasabi.com"
"#;
    let config: SiteConfig = toml::from_str(toml_str).expect("should parse");
    assert_eq!(config.media.backends.len(), 2);
    let wasabi = config.media.backends.get("wasabi").expect("wasabi");
    assert_eq!(wasabi.backend_type, "s3");
    assert_eq!(wasabi.endpoint.as_deref(), Some("https://s3.wasabi.com"));
}

#[test]
fn server_config_defaults_to_dev_mode_false() {
    // No [server] section at all → dev_mode defaults to false (fail-closed).
    let toml_str = r#"
title = "Test Site"
base_url = ""
"#;
    let config: SiteConfig = toml::from_str(toml_str).expect("should parse");
    assert!(!config.server.dev_mode);
}

#[test]
fn server_config_dev_mode_opt_in() {
    let toml_str = r#"
title = "Test Site"
base_url = ""

[server]
dev_mode = true
"#;
    let config: SiteConfig = toml::from_str(toml_str).expect("should parse");
    assert!(config.server.dev_mode);
}

#[test]
fn server_config_empty_section_keeps_default() {
    // Empty [server] section → all fields default. Future-proofs the
    // parser when fields are added; existing configs shouldn't break.
    let toml_str = r#"
title = "Test Site"
base_url = ""

[server]
"#;
    let config: SiteConfig = toml::from_str(toml_str).expect("should parse");
    assert!(!config.server.dev_mode);
}

// ── SandboxMode ──────────────────────────────────────────────────

#[test]
fn sandbox_mode_serde_roundtrip_is_kebab_case() {
    // The wire format is lowercase/kebab, NOT the Rust variant names.
    for (mode, wire) in [
        (SandboxMode::Enforced, "\"enforced\""),
        (SandboxMode::BestEffort, "\"best-effort\""),
        (SandboxMode::Off, "\"off\""),
    ] {
        assert_eq!(
            serde_json::to_string(&mode).unwrap(),
            wire,
            "serialize {mode:?}"
        );
        let back: SandboxMode = serde_json::from_str(wire).unwrap();
        assert_eq!(back, mode, "deserialize {wire}");
    }
}

#[test]
fn sandbox_mode_default_is_platform_specific() {
    // Linux defaults closed (Enforced); other platforms default Off so local
    // dev is not blocked by a sandbox that cannot be built there.
    #[cfg(target_os = "linux")]
    assert_eq!(SandboxMode::default(), SandboxMode::Enforced);
    #[cfg(not(target_os = "linux"))]
    assert_eq!(SandboxMode::default(), SandboxMode::Off);
}

#[test]
fn sandbox_mode_from_str_parses_and_rejects() {
    assert_eq!(
        "enforced".parse::<SandboxMode>().unwrap(),
        SandboxMode::Enforced
    );
    assert_eq!(
        "best-effort".parse::<SandboxMode>().unwrap(),
        SandboxMode::BestEffort
    );
    assert_eq!("  OFF ".parse::<SandboxMode>().unwrap(), SandboxMode::Off);
    assert!("bogus".parse::<SandboxMode>().is_err());
}

#[test]
fn media_config_sandbox_defaults_and_parses_from_toml() {
    // Absent → default per platform.
    let cfg = MediaConfig::default();
    assert_eq!(cfg.sandbox, SandboxMode::default());
    // Present in `[media]` → parsed via serde kebab-case.
    let toml_str = r#"
title = "T"
base_url = ""

[media]
backend = "local"
sandbox = "best-effort"
"#;
    let sc: SiteConfig = toml::from_str(toml_str).expect("should parse");
    assert_eq!(sc.media.sandbox, SandboxMode::BestEffort);
}

#[test]
fn toml_legacy_format_still_works() {
    let toml_str = r#"
title = "Test Site"
base_url = "http://localhost:8080"

[media]
backend = "local"
"#;
    let config: SiteConfig = toml::from_str(toml_str).expect("should parse");
    assert!(config.media.backends.is_empty());
    assert_eq!(config.media.backend, "local");
    let resolved = config.media.resolved_backends();
    assert_eq!(resolved.len(), 1);
    assert!(resolved.contains_key("local"));
}

#[test]
fn secrets_apply_to_named_backends() {
    let mut config = SiteConfig {
        title: "Test".into(),
        base_url: "http://localhost".into(),
        description: None,
        default_theme: None,
        homepage_theme: None,
        api_token_hash: None,
        setup_token_hash: None,
        instance_host: None,
        trusted_proxies: Vec::new(),
        posts_per_page: None,
        locale: None,
        date_format: None,
        headers: HeadersConfig::default(),
        git: GitConfig::default(),
        media: MediaConfig {
            backends: {
                let mut m = HashMap::new();
                m.insert(
                    "wasabi".to_string(),
                    BackendConfig {
                        backend_type: "s3".into(),
                        endpoint: Some("https://s3.wasabi.com".into()),
                        bucket: Some("b".into()),
                        region: None,
                        access_key: None,
                        secret_key: None,
                        public_url: Some("https://cdn.wasabi.com".into()),
                        path_style: false,
                    },
                );
                m
            },
            ..MediaConfig::default()
        },
        hooks: HooksConfig::default(),
        editor: EditorConfig::default(),
        default_license: None,
        default_visibility: None,
        icon: None,
        snippets: vec![],
        oidc: vec![],
        footer_text: None,
        admin_bar_style: None,
        show_license_footer: true,
        show_license_badge: true,
        nav_links: vec![],
        nav_pages: vec![],
        logo_url: String::new(),
        logo_position: String::new(),
        logo_size: String::new(),
        show_title: true,
        security: SecurityConfig::default(),
        monitoring: Default::default(),
        server: ServerConfig::default(),
    };

    let mut backend_secrets = HashMap::new();
    backend_secrets.insert(
        "wasabi".to_string(),
        MediaBackendSecrets {
            access_key: Some("AKIA_TEST".into()),
            secret_key: Some("SECRET_TEST".into()),
        },
    );
    let secrets = SecretsConfig {
        media: MediaSecrets {
            backends: backend_secrets,
            ..MediaSecrets::default()
        },
        ..SecretsConfig::default()
    };

    secrets.apply_to(&mut config);

    let wasabi = config.media.backends.get("wasabi").unwrap();
    assert_eq!(wasabi.access_key.as_deref(), Some("AKIA_TEST"));
    assert_eq!(wasabi.secret_key.as_deref(), Some("SECRET_TEST"));
}

/// Who can read `.secrets.toml` after [`SiteConfig::save`].
#[cfg(unix)]
mod secrets_file {
    use super::*;
    use std::fs::{self, Permissions};
    use std::io::Read;
    use std::os::unix::fs::PermissionsExt;

    fn project() -> (tempfile::TempDir, SiteConfig) {
        let project = tempfile::tempdir().unwrap();
        fs::write(
            project.path().join("sakka.toml"),
            "title = \"Test\"\nbase_url = \"https://example.com\"\n",
        )
        .unwrap();
        let mut config = SiteConfig::load(project.path()).unwrap();
        config.git.token = Some("new-git-token".into());
        (project, config)
    }

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn a_new_secrets_file_is_readable_only_by_its_owner() {
        let (project, config) = project();
        config.save(project.path()).unwrap();
        assert_eq!(mode(&project.path().join(".secrets.toml")), 0o600);
    }

    /// Changing the mode of the file in place is not enough: an account that
    /// opened it before would read the secrets written after.
    #[test]
    fn a_save_closes_a_secrets_file_that_other_accounts_can_read() {
        let (project, config) = project();
        let path = project.path().join(".secrets.toml");
        fs::write(&path, "[git]\ntoken = \"old-git-token\"\n").unwrap();
        fs::set_permissions(&path, Permissions::from_mode(0o644)).unwrap();
        let mut opened_before = fs::File::open(&path).unwrap();

        config.save(project.path()).unwrap();

        assert_eq!(mode(&path), 0o600);
        let mut seen = String::new();
        opened_before.read_to_string(&mut seen).unwrap();
        assert!(!seen.contains("new-git-token"), "{seen}");
        let saved = SiteConfig::load(project.path()).unwrap();
        assert_eq!(saved.git.token.as_deref(), Some("new-git-token"));
    }
}

/// An operator may have typed a secret into `sakka.toml`. The first save moves
/// it, so it must not leave that file before the secrets file holds it.
#[test]
fn a_save_that_cannot_write_the_secrets_keeps_the_one_in_sakka_toml() {
    let project = tempfile::tempdir().unwrap();
    let path = project.path().join("sakka.toml");
    std::fs::write(
        &path,
        "title = \"Test\"\nbase_url = \"https://example.com\"\n[git]\ntoken = \"typed-token\"\n",
    )
    .unwrap();
    let config = SiteConfig::load(project.path()).unwrap();
    assert_eq!(config.git.token.as_deref(), Some("typed-token"));
    // A file cannot take the place of a folder.
    std::fs::create_dir(project.path().join(".secrets.toml")).unwrap();

    assert!(config.save(project.path()).is_err());

    let kept = std::fs::read_to_string(&path).unwrap();
    assert!(kept.contains("typed-token"), "{kept}");
}

/// What [`SiteConfig::save`] does to `sakka.toml` itself.
#[cfg(unix)]
mod settings_file {
    use super::*;
    use std::fs::{self, Permissions};
    use std::os::unix::fs::{MetadataExt, PermissionsExt, chown, lchown, symlink};
    use std::path::PathBuf;

    /// The account `nobody` on most systems. Only its number matters here.
    const OTHER: u32 = 65534;

    fn project() -> (tempfile::TempDir, PathBuf, SiteConfig) {
        let project = tempfile::tempdir().unwrap();
        let path = project.path().join("sakka.toml");
        fs::write(&path, "title = \"Old\"\nbase_url = \"\"\n").unwrap();
        let mut config = SiteConfig::load(project.path()).unwrap();
        config.title = "New".into();
        (project, path, config)
    }

    #[test]
    fn a_save_keeps_its_mode_and_owner() {
        let (project, path, config) = project();
        fs::set_permissions(&path, Permissions::from_mode(0o640)).unwrap();
        // Only root can give a file away.
        let root = fs::metadata(&path).unwrap().uid() == 0;
        if root {
            chown(&path, Some(OTHER), Some(OTHER)).unwrap();
        }
        let before = fs::metadata(&path).unwrap();

        config.save(project.path()).unwrap();

        let after = fs::metadata(&path).unwrap();
        assert_eq!(
            (after.ino(), after.uid(), after.mode() & 0o777),
            (before.ino(), before.uid(), 0o640)
        );
        assert!(fs::read_to_string(&path).unwrap().contains("New"));
    }

    #[test]
    fn a_save_follows_a_link_of_the_account_that_runs_it() {
        let (project, path, config) = project();
        let elsewhere = tempfile::tempdir().unwrap();
        let target = elsewhere.path().join("settings");
        fs::rename(&path, &target).unwrap();
        symlink(&target, &path).unwrap();

        config.save(project.path()).unwrap();

        assert!(fs::symlink_metadata(&path).unwrap().is_symlink());
        assert!(fs::read_to_string(&target).unwrap().contains("New"));
    }

    /// A new token that was not shown yet would lock everyone out.
    #[test]
    fn a_save_that_cannot_write_the_settings_changes_no_secret() {
        let (project, path, mut config) = project();
        // Root can write to it all the same.
        if fs::metadata(&path).unwrap().uid() == 0 {
            return;
        }
        let secrets = project.path().join(".secrets.toml");
        fs::write(&secrets, "api_token_hash = \"old\"\n").unwrap();
        fs::set_permissions(&path, Permissions::from_mode(0o444)).unwrap();
        let before = fs::read_to_string(&path).unwrap();
        for new in [Some("new".to_owned()), None] {
            config.api_token_hash = new;
            let error = config.save(project.path()).unwrap_err();
            assert!(format!("{error:#}").contains("sakka.toml"), "{error:#}");
            assert!(fs::read_to_string(&secrets).unwrap().contains("old"));
            assert_eq!(fs::read_to_string(&path).unwrap(), before);
        }
    }

    /// Another account that can write to the folder can put a link in the place
    /// of the file while root waits at a prompt.
    #[test]
    fn root_saves_nothing_if_another_account_made_a_link() {
        let system = tempfile::tempdir().unwrap();
        let existing = system.path().join("existing");
        fs::write(&existing, b"system").unwrap();
        for target in [existing.clone(), system.path().join("missing")] {
            let (project, path, mut config) = project();
            if fs::metadata(&path).unwrap().uid() != 0 {
                return;
            }
            fs::set_permissions(project.path(), Permissions::from_mode(0o777)).unwrap();
            let secrets = project.path().join(".secrets.toml");
            fs::write(&secrets, "api_token_hash = \"old\"\n").unwrap();
            config.api_token_hash = Some("new".into());
            fs::remove_file(&path).unwrap();
            symlink(&target, &path).unwrap();
            lchown(&path, Some(OTHER), Some(OTHER)).unwrap();

            let error = config.save(project.path()).unwrap_err();

            assert!(format!("{error:#}").contains("sakka.toml"), "{error:#}");
            assert!(format!("{error:#}").contains("it is a link"), "{error:#}");
            // A new token that was not shown yet would lock everyone out.
            assert!(fs::read_to_string(&secrets).unwrap().contains("old"));
        }
        assert_eq!(fs::read(&existing).unwrap(), b"system");
        assert_eq!(fs::read_dir(system.path()).unwrap().count(), 1);
    }
}
