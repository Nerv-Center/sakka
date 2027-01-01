//! Server startup and listener lifecycle; background jobs are registered separately.

use crate::serve::*;
mod source_refresh;

#[cfg(test)]
mod owned_restore_tests;
#[cfg(test)]
mod private_output_gate_tests;
#[cfg(test)]
mod recovery_tests;
#[cfg(test)]
mod sandbox_mode_tests;

async fn load_configuration(
    project: &std::path::Path,
    pool: &db::Pool,
) -> Result<(SiteConfig, crate::mutation_store::WriteGate), crate::api::ApiError> {
    let gate = crate::mutation_store::recovery::acquire(project, pool).await?;
    // After recovery, which refuses a file whose mode changed since the crash.
    close_to_other_accounts(&project.join(".secrets.toml"));
    let config = crate::site_config::load(project).await?;
    Ok((config, gate))
}

/// Earlier versions left the secrets file and the databases readable by every
/// account. A file whose mode cannot be changed does not stop the start.
fn close_to_other_accounts(file: &std::path::Path) {
    let Err(error) = sakka_content::private_file::restrict(file) else {
        return;
    };
    let file = file.display();
    let cause = error.get_ref();
    if cause.is_some_and(|cause| cause.is::<sakka_content::private_file::RefusedLink>()) {
        // `chown` and `chmod` change the file that the link names, and the next
        // start would refuse the link again.
        tracing::warn!(
            "Other accounts may be able to read {file}. It is a link that another account made, \
             so root does not follow it. Make the link again as root, then restart Sakka."
        );
    } else {
        tracing::warn!(
            "Other accounts may be able to read {file}, and its mode cannot be changed: {error}. \
             Give the file to the account that runs Sakka and set its mode to 600."
        );
    }
}

/// Sakka's sandbox setting as the encoders' type. `sakka.toml` is parsed into
/// sakka-content's `SandboxMode`; baitai-media has its own type with the same
/// variants and wire strings.
fn sandbox_mode(mode: sakka_content::config::SandboxMode) -> baitai_media::confine::SandboxMode {
    use baitai_media::confine::SandboxMode as Baitai;
    use sakka_content::config::SandboxMode as Sakka;
    match mode {
        Sakka::Enforced => Baitai::Enforced,
        Sakka::BestEffort => Baitai::BestEffort,
        Sakka::Off => Baitai::Off,
    }
}

/// Every server checks the shared publication state before leasing a public
/// generation, so a privacy change cannot leave an older snapshot readable.
async fn serve_public_output(
    pool: db::Pool,
    output: PathBuf,
    request: Request,
) -> axum::response::Response {
    match db::build_revision::public_pages_ready(&pool).await {
        Ok(true) => crate::publication::serve(output, request).await,
        Ok(false) => unavailable_public_output(),
        Err(error) => {
            tracing::error!(%error, "Cannot verify public output privacy state");
            unavailable_public_output()
        }
    }
}

fn unavailable_public_output() -> axum::response::Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::RETRY_AFTER, "1"),
        ],
        "Site build unavailable",
    )
        .into_response()
}

async fn restore_owned_exports(pool: &db::Pool, content: &std::path::Path) -> Result<()> {
    if !db::space_exports::restore::needed(pool).await? {
        return Ok(());
    }
    // A space stored with a slug the build rejects has no export to restore
    // and would stop the read; skip it so the server still starts.
    let (owners, skipped): (Vec<_>, Vec<_>) = db::spaces::list(pool)
        .await?
        .into_iter()
        .map(|s| s.slug)
        .partition(|slug| sakka_content::identifier::valid_address_part(slug));
    if !skipped.is_empty() {
        tracing::warn!(
            "Published pages, navigation and Portals not restored for {} space(s) whose slug breaks the identifier rule: {}",
            skipped.len(),
            skipped.join(", ")
        );
    }
    let content = content.to_owned();
    let snapshots = tokio::task::spawn_blocking(move || {
        sakka_content::content::graph::ContentGraph::read_owned_exports(&content, &owners)
    })
    .await??;
    let restored = db::space_exports::restore::restore(pool, snapshots).await?;
    if restored.documents > 0 {
        tracing::info!(
            restored = restored.documents,
            "Restored published space pages, navigation and Portals"
        );
    }
    let links = &restored.links_to_left_out;
    if !links.is_empty() {
        const NAMED: usize = 3;
        let mut named = links
            .iter()
            .take(NAMED)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        if links.len() > NAMED {
            named.push_str(&format!(" (and {} more)", links.len() - NAMED));
        }
        let (noun, possessive) = if links.len() == 1 {
            ("address", "its")
        } else {
            ("addresses", "their")
        };
        tracing::warn!(
            "Restored pages, navigation and Portals link to {} {noun} left out of the site because {possessive} slug breaks the identifier rule: {named}",
            links.len()
        );
    }
    let links = &restored.links_to_private_spaces;
    if !links.is_empty() {
        let (subject, action) = if links.len() == 1 {
            (
                "link or post list led into a private space; that part was",
                "Add it again when the space is public.",
            )
        } else {
            (
                "links or post lists led into private spaces; those parts were",
                "Add them again when the spaces are public.",
            )
        };
        tracing::warn!(
            "{} {subject} not restored: {}. {action}",
            links.len(),
            sakka_content::navigation::private_links::named(links)
        );
    }
    Ok(())
}

/// The built site behind the publication privacy gate.
fn public_output_service(pool: db::Pool, output: PathBuf) -> axum::routing::MethodRouter {
    axum::routing::any(move |request: Request| {
        serve_public_output(pool.clone(), output.clone(), request)
    })
}

/// Reader routes mounted beside `/api`: media files, with the built site as
/// the fallback.
pub(super) fn reader_routes(state: Arc<AppState>) -> Router {
    let public = public_output_service(state.pool.clone(), state.output_dir.clone());
    Router::new()
        .route(
            "/media/{*path}",
            axum::routing::get(serve_media).with_state(state),
        )
        .fallback_service(public)
}

pub fn run(
    project_dir: PathBuf,
    output_dir: PathBuf,
    port: u16,
    bind: &str,
    watch: bool,
) -> Result<()> {
    let _serving_lease = crate::maintenance::serving(&project_dir)?;
    crate::project_lock::permissions::restore(&project_dir)?;
    // Initialise structured logging. RUST_LOG controls verbosity (e.g.
    // RUST_LOG=info or RUST_LOG=sakka=debug,tower_http=warn).
    // Defaults to INFO when RUST_LOG is unset.
    tracing_subscriber::fmt()
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stderr()))
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    #[cfg(target_os = "linux")]
    super::open_files::raise_limit();

    let rt = tokio::runtime::Runtime::new()?;
    rt.block_on(async move {
        for file in db::database_files::paths(&project_dir) {
            close_to_other_accounts(&file);
        }
        // Database selection uses the fixed local path or DATABASE_URL, not
        // mutable project configuration that may require restoration.
        let (pool, upgrade) = db::init_with_upgrade_report(&project_dir).await?;
        if upgrade.upgraded > 0 {
            tracing::info!(upgraded = upgrade.upgraded, "Post records upgraded");
        }
        for (location, reason) in &upgrade.skipped {
            tracing::warn!(%location, %reason, "Post record skipped by the upgrade");
        }
        for warning in crate::commands::submit_key_warnings(&pool).await? {
            tracing::warn!("{warning}");
        }
        let (config, startup_gate) = load_configuration(&project_dir, &pool).await
            .map_err(|error| anyhow::anyhow!("Cannot load startup sources ({})", error.status()))?;

        // Install the media-subprocess confinement policy before anything can
        // spawn an encoder. run_with_timeout reads this process-wide value; in
        // 'enforced' mode on a kernel without landlock it will refuse render
        // jobs rather than run untrusted media tools unconfined.
        baitai_media::confine::set_sandbox_mode(sandbox_mode(config.media.sandbox));
        if let Some(message) = crate::api::media::video_previews_off_message() {
            tracing::warn!("{message}");
        }

        // Fail-closed: a missing api_token_hash means the auth middleware
        // would inject __dev__ admin for unauthenticated requests. Refuse to
        // start unless the operator has explicitly opted in via
        // [server].dev_mode = true. This prevents a forgotten
        // `sakka token generate` from silently exposing admin on the network.
        if let Err(msg) = check_dev_mode_consent(
            config.api_token_hash.is_some(),
            config.server.dev_mode,
        ) {
            bail!("{msg}");
        }

        // Warn if base_url uses HTTP on a non-localhost host. Session tokens,
        // passkeys, and API tokens are sent over the wire — HTTP exposes them
        // to MITM interception. This doesn't block startup (development use),
        // but makes the risk visible.
        if let Ok(url) = url::Url::parse(&config.base_url)
            && url.scheme() == "http"
            && has_public_host(&url)
        {
            tracing::warn!(
                "base_url '{}' uses HTTP — session tokens and passkeys are \
                 vulnerable to interception. Use HTTPS in production \
                 (reverse proxy with TLS recommended).",
                config.base_url
            );
        }

        // Install the trusted-proxy set for real-client-IP resolution. Behind a
        // reverse proxy the firewall and audit log must act on the client from
        // X-Forwarded-For (only when the peer is a trusted proxy), not the
        // proxy's own address.
        let (proxies, ignored) = split_proxies(&config.trusted_proxies);
        let trusted_proxies = crate::api::client_ip::TrustedProxies::from_strings(&proxies);
        for entry in ignored {
            tracing::warn!("trusted_proxies: {entry:?} is not an IP address or range and is ignored.");
        }
        if let Some(warning) = unnamed_proxy_warning(&config.base_url, &trusted_proxies) {
            tracing::warn!("{warning}");
        }
        if !trusted_proxies.is_empty() {
            // A very broad trusted range (a whole /8, or 0.0.0.0/0) trusts far
            // more than the reverse proxy: any host inside it can then forge
            // X-Forwarded-For to spoof its client IP past the firewall / audit
            // log. Warn so the operator narrows it to the specific proxy address.
            for entry in &proxies {
                let e = entry.trim();
                let broad = matches!(e, "0.0.0.0/0" | "::/0")
                    || e.split_once('/')
                        .and_then(|(_, p)| p.parse::<u32>().ok())
                        .is_some_and(|prefix| if e.contains(':') { prefix < 16 } else { prefix < 8 });
                if broad {
                    tracing::warn!(
                        entry = %e,
                        "trusted_proxies contains a very broad range — any host inside it can \
                         forge X-Forwarded-For to spoof its client IP past the firewall. Trust \
                         only the specific reverse-proxy address(es)."
                    );
                }
            }
            tracing::info!(
                "trusted_proxies configured ({} entr{}); real client IP resolved \
                 from X-Forwarded-For for those peers.",
                proxies.len(),
                if proxies.len() == 1 { "y" } else { "ies" },
            );
        }

        let local_media_backends = media::local_backend_names(&config.media);
        let media_backends = media::create_backends(&config.media, &project_dir)?;
        let default_backend = config.media.default_backend_name().to_string();
        let startup_media_backends =
            crate::api::media_config::MediaBackendDefinitions::read(&config.media);
        // Global ceiling (bytes) on the regenerable variant cache. 0 = unlimited.
        // Enforced by the hourly cleanup loop below (local backend only).
        let variant_cache_max_bytes = config.media.variant_cache_max_bytes;

        // Initialise SQLite index. Runs migrations on first start; no-op on subsequent starts.

        // Seed mutable site settings into DB on first startup (idempotent).
        if let Err(e) = db::settings::seed_site_settings(
            &pool,
            &config.title,
            config.description.as_deref(),
            config.default_theme.as_deref(),
            config.locale.as_deref(),
            config.date_format.as_deref(),
            config.posts_per_page,
        ).await {
            tracing::warn!("Failed to seed site settings into DB (non-fatal): {}", e);
        }

        // Migrate contacts page from settings keys to pages table (idempotent).
        match db::pages::migrate_contacts_to_pages(&pool).await {
            Ok(true) => tracing::info!("Migrated contacts page to standalone pages system"),
            Ok(false) => {}
            Err(e) => tracing::warn!("Contacts migration failed (non-fatal): {e}"),
        }

        // Migrate space themes from spaces.theme column to theme_assignments (idempotent).
        match db::theme_assignments::migrate_space_themes(&pool).await {
            Ok(true) => tracing::info!("Migrated space themes to theme_assignments"),
            Ok(false) => {}
            Err(e) => tracing::warn!("Space theme migration failed (non-fatal): {e}"),
        }

        // Move the legacy home sections setting into the home Portal (once).
        match db::home_portal::migrate_home_sections(&pool).await {
            Ok(Some(dropped)) => {
                tracing::info!("Moved the home sections setting into the home Portal");
                for line in dropped {
                    tracing::warn!("{line}");
                }
            }
            Ok(None) => {}
            Err(e) => tracing::warn!("Home sections migration failed (non-fatal): {e}"),
        }

        let content_dir = project_dir.join("content");

        // Ingest space/category TOML config into DB on first boot (idempotent).
        match db::spaces::ingest_from_filesystem(&pool, &content_dir).await {
            Ok((s, c)) if s > 0 || c > 0 => {
                tracing::info!("Ingested {s} spaces and {c} categories from TOML into DB");
            }
            Err(e) => tracing::warn!("Space/category TOML ingestion failed (non-fatal): {e}"),
            _ => {}
        }

        let upgraded_files = crate::upgrade_documents::upgrade_files(&pool, &project_dir).await;
        db::posts::sync_from_dir(&pool, &content_dir).await?;
        restore_owned_exports(&pool, &content_dir).await?;
        for space in db::permissions::private_spaces_without_admins(&pool).await? {
            tracing::warn!(%space, "Private space has no space administrator; local ownership repair is required");
        }

        source_refresh::refresh(project_dir.clone(), pool.clone(), startup_gate).await
            .map_err(|error| anyhow::anyhow!("Cannot refresh startup sources ({})", error.status()))?;
        // Startup and later rebuilds share the same public-only input policy.
        let commit_queue = crate::source_git::queue(
            project_dir.clone(),
            pool.clone(),
            std::time::Duration::from_millis(COMMIT_QUEUE_WINDOW_MS),
        );
        crate::upgrade_documents::commit_written(&pool, &commit_queue, &upgraded_files.written).await;
        let build_queue = crate::builder::BuildQueue::new(
            project_dir.clone(), output_dir.clone(), pool.clone(),
        );
        build_queue.set_commits(commit_queue.clone());
        build_queue.set_local_media_backends(local_media_backends.clone());
        tracing::info!("Building site...");
        match build_queue.build().await {
            Ok(report) => {
                for ex in &report.theme_exclusions {
                    tracing::warn!("Startup build: theme '{}' excluded ({})", ex.theme, ex.reason);
                }
                for post in &report.invalid_publish_times {
                    tracing::warn!(
                        "Startup build: post {} hidden, publish_at {:?} is not an RFC 3339 time with a timezone",
                        post.post,
                        post.publish_at
                    );
                }
            }
            Err(e) => tracing::error!("Build failed: {}", e),
        }

        // One-time migration: import legacy .manifest.json into the media table.
        // Idempotent — skips when the table already contains rows.
        let manifest_path = project_dir.join("media").join(".manifest.json");
        if let Err(e) = db::media::sync_from_manifest(&pool, &manifest_path).await {
            tracing::warn!("media manifest migration failed (non-fatal): {}", e);
        }

        // Pre-warm the dummy argon2id hash used for timing-safe login. This
        // triggers the LazyLock computation now rather than on the first
        // login request for a non-existent user.
        let _ = &*crate::api::auth::DUMMY_HASH;

        // Build the WebAuthn instance. RP ID and origin are derived from
        // `base_url` in sakka.toml — no extra config field required.
        //
        // base_url unset → fall back to localhost (development / CI).
        // base_url set but unusable (IP literal, unparseable, no host) → bail.
        // The W3C WebAuthn spec requires the RP ID to be an effective domain,
        // which excludes IP literals; silently falling back to "localhost"
        // would brick passkey enrolment for every non-loopback caller without
        // any startup signal to the operator.
        let webauthn = Arc::new({
            let maybe = url::Url::parse(&config.base_url).ok().and_then(|u| {
                let host = u.host_str()?.to_string();
                webauthn_rs::prelude::WebauthnBuilder::new(&host, &u)
                    .ok()?
                    .rp_name(&config.title)
                    .build()
                    .ok()
            });
            match maybe {
                Some(wa) => wa,
                None if config.base_url.is_empty() => {
                    tracing::info!(
                        "base_url is unset; passkey registration will use localhost \
                         as RP (development mode). Set base_url to a hostname for \
                         production deployments."
                    );
                    let origin = url::Url::parse(&format!("http://localhost:{port}"))?;
                    let loopback = url::Url::parse(&format!("http://127.0.0.1:{port}"))?;
                    // Dev mode: accept both localhost and 127.0.0.1, on any port
                    webauthn_rs::prelude::WebauthnBuilder::new("localhost", &origin)?
                        .allow_any_port(true)
                        .append_allowed_origin(&loopback)
                        .rp_name(&config.title)
                        .build()?
                }
                None => {
                    bail!(
                        "base_url '{}' is not usable for WebAuthn. The RP ID must be \
                         a hostname per the W3C spec (IP literals like 192.168.x.y are \
                         rejected). Set base_url to a hostname — e.g. \
                         http://sakka.lan:4444 with `192.168.x.y sakka.lan` in /etc/hosts \
                         on each LAN client, or https://sakka.example.com behind a \
                         reverse proxy — and restart.",
                        config.base_url
                    );
                }
            }
        });

        // Resolve OIDC provider metadata at startup. For providers with
        // `issuer_url`, fetch the discovery document via ureq (sync HTTP,
        // wrapped in spawn_blocking). Providers that fail to resolve are
        // logged and skipped — the server starts normally regardless.
        let oidc_providers: Vec<OidcProviderMeta> = {
            let mut resolved = Vec::new();
            for p in &config.oidc {
                let client_secret = match &p.client_secret {
                    Some(s) => Zeroizing::new(s.clone()),
                    None => {
                        tracing::warn!(
                            "OIDC provider '{}': no client_secret configured, skipping",
                            p.name
                        );
                        continue;
                    }
                };
                let scopes = p.scopes.clone().unwrap_or_else(|| {
                    vec![
                        "openid".to_string(),
                        "profile".to_string(),
                        "email".to_string(),
                    ]
                });

                let meta = if let Some(ref issuer) = p.issuer_url {
                    let discovery_url = format!(
                        "{}/.well-known/openid-configuration",
                        issuer.trim_end_matches('/')
                    );
                    let result = tokio::task::spawn_blocking({
                        let url = discovery_url.clone();
                        move || {
                            crate::api::oidc::fetch_discovery_document(
                                &url,
                                crate::api::oidc::OIDC_DISCOVERY_TIMEOUT,
                            )
                        }
                    })
                    .await;

                    match result {
                        Ok(Ok(body)) => {
                            match serde_json::from_str::<serde_json::Value>(&body) {
                                Ok(doc) => {
                                    let get =
                                        |key: &str| doc[key].as_str().map(str::to_string);
                                    match (
                                        get("authorization_endpoint"),
                                        get("token_endpoint"),
                                        get("userinfo_endpoint"),
                                    ) {
                                        (Some(a), Some(t), Some(u)) => {
                                            tracing::info!(
                                                "OIDC provider '{}' loaded via discovery",
                                                p.name
                                            );
                                            Some(OidcProviderMeta {
                                                name: p.name.clone(),
                                                display_name: p.display_name.clone(),
                                                client_id: p.client_id.clone(),
                                                client_secret,
                                                auth_url: a,
                                                token_url: t,
                                                userinfo_url: u,
                                                scopes,
                                                issuer: p.issuer_url.clone(),
                                            })
                                        }
                                        _ => {
                                            tracing::warn!(
                                                "OIDC provider '{}': discovery doc missing required endpoints",
                                                p.name
                                            );
                                            None
                                        }
                                    }
                                }
                                Err(e) => {
                                    tracing::warn!(
                                        "OIDC provider '{}': failed to parse discovery doc: {}",
                                        p.name,
                                        e
                                    );
                                    None
                                }
                            }
                        }
                        _ => {
                            tracing::warn!(
                                "OIDC provider '{}': discovery request failed",
                                p.name
                            );
                            None
                        }
                    }
                } else if let (Some(a), Some(t), Some(u)) = (
                    p.auth_url.clone(),
                    p.token_url.clone(),
                    p.userinfo_url.clone(),
                ) {
                    tracing::info!("OIDC provider '{}' loaded from config", p.name);
                    Some(OidcProviderMeta {
                        name: p.name.clone(),
                        display_name: p.display_name.clone(),
                        client_id: p.client_id.clone(),
                        client_secret,
                        auth_url: a,
                        token_url: t,
                        userinfo_url: u,
                        scopes,
                        issuer: None, // manual config — no issuer for id_token validation
                    })
                } else {
                    tracing::warn!(
                        "OIDC provider '{}': needs issuer_url or all of \
                         auth_url/token_url/userinfo_url, skipping",
                        p.name
                    );
                    None
                };

                if let Some(m) = meta {
                    resolved.push(m);
                }
            }
            resolved
        };

        // Initialize firewall database (separate from content DB)
        let firewall_pool = sakka_db::firewall::init(&project_dir).await?;

        // Share token secret: derive from api_token_hash if set, otherwise
        // generate a random 32-byte hex string. The random fallback is unique
        // per process — share links won't survive a server restart, but this
        // is far safer than a hardcoded default any attacker can look up.
        let share_secret = match &config.api_token_hash {
            Some(hash) => hash.clone(),
            None => {
                let secret = sakka_auth::generate_token();
                tracing::warn!(
                    "No api_token configured — share token secret is ephemeral. \
                     Share links will break on server restart. Configure an API \
                     token in sakka.toml for persistent share links."
                );
                secret
            }
        };

        // Read before `config` is partly moved into the state below.
        let startup_settings = crate::api::settings_scoped::RestartSettings::read(
            &db::settings::get_all(&pool).await?,
            &config,
        );

        let state = Arc::new(AppState {
            trusted_proxies: Arc::new(trusted_proxies),
            project_dir: project_dir.clone(),
            output_dir: output_dir.clone(),
            api_token_hash: config.api_token_hash,
            dev_mode: config.server.dev_mode,
            instance_host: config.instance_host.clone(),
            share_secret,
            is_https: config.base_url.starts_with("https://"),
            media_backends,
            local_media_backends,
            default_backend,
            startup_media_backends,
            // Opt-in: when both are set, baitai jobs go to the standalone hub.
            baitai_hub_url: std::env::var("BAITAI_HUB_URL").ok().filter(|s| !s.is_empty()),
            baitai_submit_key: std::env::var("BAITAI_SUBMIT_KEY").ok().filter(|s| !s.is_empty()),
            baitai_admin_key: std::env::var("BAITAI_ADMIN_KEY").ok().filter(|s| !s.is_empty()),
            hub_log_jobs: Arc::default(),
            public_base_url: config.base_url.clone(),
            instance_token_digest: std::sync::OnceLock::new(),
            login_backoff: Arc::new(LoginBackoff::new(
                std::time::Duration::from_secs(BACKOFF_MAX_DELAY_SECS),
                std::time::Duration::from_secs(BACKOFF_EXPIRY_SECS),
                BACKOFF_MAX_ENTRIES,
            )),
            package_cache: Arc::new(PackageCache::new()),
            pool: pool.clone(),
            session_cache: Arc::new(SessionCache::new()),
            lsp_semaphore: Arc::new(tokio::sync::Semaphore::new(MAX_LSP_CONNECTIONS)),
            conversion_semaphore: Arc::new(tokio::sync::Semaphore::new(MAX_CONVERSION_TASKS)),
            upload_semaphore: Arc::new(tokio::sync::Semaphore::new(2)),
            upload_slots: Arc::default(),
            stopping: tokio::sync::watch::Sender::new(false),
            media_renames: Arc::default(),
            investigation_semaphore: Arc::new(tokio::sync::Semaphore::new(2)),
            preview_slots: Arc::default(),
            preview_rate_limiter: TokenBucket::new(PREVIEW_BURST, PREVIEW_REFILL_PER_SEC),
            compiler: crate::compiler_process::supervisor::shared().clone(),
            svg_validator: crate::compiler_process::supervisor::svg_validator().clone(),
            raster_uploads: crate::compiler_process::supervisor::raster_uploads().clone(),
            baitai_api_limiter: TokenBucket::new(
                crate::api::baitai_handler::BAITAI_API_BURST,
                crate::api::baitai_handler::BAITAI_API_REFILL_PER_SEC,
            ),
            lsp_tickets: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            webauthn,
            webauthn_reg_states:  Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            webauthn_auth_states: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            oidc_providers,
            oidc_states:         Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            oidc_exchange_codes: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            mfa_pending:         Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            totp_pending:        Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            preview_store:       Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            ip_reputation:       Arc::new(tokio::sync::RwLock::new(None)), // Loaded from DB below
            ip_reputation_rebuild: Arc::new(tokio::sync::Mutex::new(())),
            rebuild_requested:   Arc::new(std::sync::atomic::AtomicBool::new(false)),
            startup_settings,
            firewall_pool: firewall_pool.clone(),
            crawler_tarpit_slots: Arc::new(tokio::sync::Semaphore::new(32)),
        collection_observer: Arc::new(mamori::crawlers::observation::CollectionObserver::new(Default::default())),
        crawler_identity: mamori::crawlers::identity::IdentityStore::new(),
            crawler_cache: Arc::new(tokio::sync::RwLock::new(
                CrawlerCache { flags: CrawlerFlags::from_policy(CrawlerPolicy::Standard), honeypot_ips: Default::default() }
            )),
            firewall_cache: Arc::new(tokio::sync::RwLock::new(
                db::firewall::FirewallSnapshot::empty()
            )),
            commit_queue,
            build_queue,
            baitai_events: tokio::sync::broadcast::channel(256).0,
            media_sources: Default::default(),
        });

        // When a standalone hub is configured for the admin queue, relay its live
        // job-state SSE into this instance's event channel so the admin UI shows
        // hub progress in real time (the browser never talks to the hub directly).
        #[cfg(feature = "serve")]
        if let (Some(hub_url), Some(admin_key)) =
            (state.baitai_hub_url.clone(), state.baitai_admin_key.clone())
        {
            // The hub names jobs by its own ids; the admin UI by Sakka's
            // record ids.
            let (hub_events, hub_rx) = tokio::sync::broadcast::channel(256);
            crate::api::hub_jobs::spawn_event_translation(
                state.pool.clone(),
                hub_rx,
                state.baitai_events.clone(),
            );
            crate::api::baitai_client::spawn_admin_event_relay(hub_url, admin_key, hub_events);
            tracing::info!("baitai: proxying admin queue to hub at {}", state.baitai_hub_url.as_deref().unwrap_or_default());
        }

        // Load initial crawler cache from DB; a failed read keeps the
        // standard policy it starts with.
        CrawlerCache::refresh(&state.crawler_cache, &pool).await;

        if let Err(error) = crawler_observer::refresh_config(&state).await {
            tracing::warn!(%error, "could not load crawler observation configuration");
        }
        crawler_observer::spawn_workers(&state);

        // Load initial firewall snapshot from DB
        {
            match db::firewall::FirewallSnapshot::load(&firewall_pool).await {
                Ok(snapshot) => *state.firewall_cache.write().await = snapshot,
                Err(e) => tracing::warn!("Failed to load firewall snapshot (non-fatal): {e}"),
            }
        }

        // Load IP reputation config from DB settings. The field is lock-wrapped
        // so a later settings change can swap the checker at runtime — this
        // startup population uses the same write path, not a special case. A
        // settings-read error here just leaves no checker installed (there is
        // no prior one to fall back to at startup) — unlike the
        // settings-triggered rebuild later, which keeps the outgoing checker
        // on the same kind of error instead of going dark.
        let ip_reputation_checker = match build_ip_reputation_checker(&pool).await {
            Ok(checker) => checker.map(Arc::new),
            Err(e) => {
                tracing::warn!("Failed to load IP reputation settings at startup (starting without it): {e}");
                None
            }
        };
        if ip_reputation_checker.is_some() {
            println!("IP reputation checking enabled");
        }
        *state.ip_reputation.write().await = ip_reputation_checker;

        background::start(&state, &project_dir, &pool, watch, variant_cache_max_bytes);

        let has_token = state.api_token_hash.is_some();
        let robots_state = state.clone();
        let media_state = state.clone();
        let crawler_state = state.clone();
        let cms_state = state.clone();
        let policy_state = state.clone();
        // The firewall + general rate limit wrap the whole app (see
        // `apply_global_limits` below), so keep a handle to the state after
        // `router()` consumes it.
        let global_limit_state = state.clone();
        let stopping = state.stopping.clone();
        let (api_routes,maintenance) = api::protected_router(state).into_parts();

        // Serve static files, falling back to 404.html for missing paths
        let fallback = public_output_service(pool.clone(), output_dir.clone());

        // Serve media files directly from media/ directory
        let media_dir = project_dir.join("media");
        let _ = std::fs::create_dir_all(&media_dir);
        if let Err(error) = api::media::remove_unfinished_uploads(&project_dir) {
            tracing::warn!("could not remove unfinished uploads: {error:#}");
        }

        // CMS SPA: serve embedded web assets at /_kanri/

        let security_headers = Arc::new(security_header_map(&config.headers, &config.base_url)?);
        let page_policy = policy::default_page_policy(&config.headers, &security_headers);
        // Reports a storage that a configured policy leaves out.
        media_sources::for_pages(&policy_state).await;
        // Dynamic robots.txt + honeypot trap routes (read crawler policy from DB)
        let crawler_routes = Router::new()
            .route("/robots.txt", axum::routing::get(serve_robots_txt))
            .route(crate::CRAWLER_TRAP_PATH, axum::routing::get(honeypot_trap))
            .with_state(robots_state);

        let application = Router::new()
            .nest("/api", api_routes)
            .merge(crawler_routes)
            .route("/_kanri", axum::routing::get(serve_cms).with_state(cms_state.clone()))
            .route("/_kanri/", axum::routing::get(serve_cms).with_state(cms_state.clone()))
            .route("/_kanri/{*path}", axum::routing::get(serve_cms).with_state(cms_state.clone()))
            // Public invite landing page — served as SPA with URL rewrite
            .route("/invite/{token}", axum::routing::get(serve_cms).with_state(cms_state))
            .merge(reader_routes(media_state));
        let app = cors::apply(application, fallback, &config.base_url, bind, port)
            .layer(axum::middleware::from_fn(move |req: Request, next: Next| {
                let path = req.uri().path().to_owned();
                async move {
                    let mut res = next.run(req).await;
                    apply_cache_headers(&path, &mut res);
                    res
                }
            }))
            .layer(axum::middleware::from_fn_with_state(
                (policy_state, page_policy),
                media_sources::page_policy,
            ))
            .layer(axum::middleware::from_fn_with_state(crawler_state, crawler_guard::reader_middleware));

        // Wrap the whole app (public reader + /media + /api) with the IP firewall
        // + reputation and the general per-IP rate limit, so a blocklisted or
        // geo-blocked IP is denied the public surface too, not only /api. These
        // sit outermost so a blocked IP is rejected before any other work.
        let app = web_config::outer(app, global_limit_state, (*security_headers).clone(), maintenance, &config.monitoring);

        // When no api_token_hash is configured, the auth middleware injects a
        // synthetic `__dev__` admin user for unauthenticated requests
        // (see the SakkaWebHost authentication adapter). That fallback is fine on a
        // loopback bind, but exposing it on a public interface would silently
        // grant admin access to anyone on the network. Downgrade to 127.0.0.1
        // and shout about it; the operator can fix it by running
        // `sakka token generate`.
        let (effective_bind, downgraded) = downgrade_bind_for_dev(bind, has_token);
        if !has_token {
            tracing::warn!("DEV MODE: no api_token_hash configured in sakka.toml.");
            tracing::warn!("DEV MODE: unauthenticated local requests are treated as __dev__ admin.");
            tracing::warn!("DEV MODE: run `sakka token generate` before exposing this instance.");
        }
        if downgraded {
            tracing::warn!(
                "Refusing to bind '{}' without an api_token_hash — listening on \
                 127.0.0.1:{} only. Generate a token to enable the requested bind.",
                bind, port
            );
        }
        let addr = format!("{}:{}", effective_bind, port);
        tracing::info!("Serving at http://{}:{}/", effective_bind, port);
        tracing::info!("CMS at http://{}:{}/_kanri/", effective_bind, port);
        tracing::info!("API at http://{}:{}/api/", effective_bind, port);
        if !has_token {
            tracing::warn!("No API token configured. All write endpoints are open to local requests.");
            tracing::warn!("Run `sakka token generate` to secure your instance.");
        }
        if watch {
            tracing::info!("Watching for changes...");
        }

        // Apply Landlock sandbox — restrict filesystem and network access
        // to only what the server needs. Gracefully degrades on older kernels.
        #[cfg(target_os = "linux")]
        {
            let worker_images: Vec<_> = std::env::current_exe().into_iter()
                .chain(crate::api::lsp::resolve_tinymist().map(|(path, _)| path)).collect();
            if let Err(e) = crate::sandbox::apply(&project_dir, port, &worker_images) {
                tracing::warn!("Landlock sandbox setup failed: {e} — continuing without sandbox");
            }
        }

        let listener = tokio::net::TcpListener::bind(&addr).await?;
        let shutdown = async move {
            shutdown_signal().await;
            stopping.send_replace(true);
        };
        kiban::server::serve(listener,app,shutdown).await?;

        Ok(())
    })
}

/// Whether `url` names a host other than this machine.
fn has_public_host(url: &url::Url) -> bool {
    url.has_host() && !crate::api::names_this_machine(url)
}

/// Splits `trusted_proxies` into the entries that name a proxy and the ones
/// that are no address or range.
pub(super) fn split_proxies(entries: &[String]) -> (Vec<String>, Vec<String>) {
    entries.iter().cloned().partition(|entry| {
        crate::api::client_ip::TrustedProxies::parse(std::slice::from_ref(entry)).is_ok()
    })
}

/// The startup warning for a site with a public address and no trusted proxy.
/// Such a site usually has a reverse proxy in front, and its address is
/// missing from the configuration.
pub(super) fn unnamed_proxy_warning(
    base_url: &str,
    trusted: &crate::api::client_ip::TrustedProxies,
) -> Option<String> {
    let public = url::Url::parse(base_url).is_ok_and(|url| has_public_host(&url));
    (trusted.is_empty() && public).then(|| {
        format!(
            "trusted_proxies has no IP address and base_url is {base_url}. Behind a reverse proxy, \
             Sakka then does not see the visitor's address, so the firewall and the second factor \
             for administrators may not apply. Make the proxy send X-Forwarded-For and add its IP \
             address to trusted_proxies in sakka.toml."
        )
    })
}

/// Returns true when `bind` resolves to a loopback address (127.0.0.1, ::1,
/// 127.x.y.z, or the literal "localhost"). Used to decide whether the
/// no-token __dev__ admin fallback is safe to expose at the bind address.
pub(super) fn is_loopback_bind(bind: &str) -> bool {
    if bind == "localhost" {
        return true;
    }
    bind.parse::<std::net::IpAddr>()
        .map(|ip| ip.is_loopback())
        .unwrap_or(false)
}

/// Bail message shown when neither api_token_hash nor [server].dev_mode is set.
/// Public so the unit test can match against it.
const DEV_MODE_CONSENT_BAIL: &str = "sakka.toml is missing api_token_hash AND [server].dev_mode is not enabled.\n\n\
     An API token is required to start the server. Choose one:\n\
     \n\
     1. Production: run `sakka token generate` to configure an API token, \
     then copy the hash into sakka.toml under api_token_hash = \"…\"\n\
     \n\
     2. Development: add to sakka.toml to opt into the __dev__ admin \
     fallback (loopback-only, see warnings on startup):\n\
     \n\
         [server]\n\
         dev_mode = true\n";

/// Fail-closed gate: refuse to start when no token is configured AND the
/// operator has not explicitly opted into dev mode. This prevents a fresh
/// deploy that forgot to run `sakka token generate` from silently falling
/// back to `__dev__` admin and exposing it (loopback or otherwise).
pub(super) fn check_dev_mode_consent(has_token: bool, dev_mode: bool) -> Result<(), &'static str> {
    if !has_token && !dev_mode {
        Err(DEV_MODE_CONSENT_BAIL)
    } else {
        Ok(())
    }
}

/// Decide the effective bind address for the server.
///
/// When `has_token` is false, the auth middleware injects an `__dev__` admin
/// user for unauthenticated requests. That behaviour must not reach the
/// network, so a non-loopback `bind` is downgraded to `127.0.0.1` and the
/// caller is expected to log a warning. Returns `(effective_bind, downgraded)`
/// so the caller can decide whether to emit a warning.
pub(super) fn downgrade_bind_for_dev(bind: &str, has_token: bool) -> (String, bool) {
    if has_token || is_loopback_bind(bind) {
        return (bind.to_string(), false);
    }
    ("127.0.0.1".to_string(), true)
}
