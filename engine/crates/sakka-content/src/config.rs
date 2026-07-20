use std::collections::HashMap;

use anyhow::{Context, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// A custom navigation link entry.
#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct NavLink {
    pub label: String,
    pub url: String,
    #[serde(default)]
    pub icon: String,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct SiteConfig {
    pub title: String,
    pub base_url: String,
    pub description: Option<String>,
    pub default_theme: Option<String>,
    /// Theme used for the homepage. Falls back to `default_theme` if unset.
    pub homepage_theme: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_token_hash: Option<String>,
    /// One-time first-admin setup token hash. Stored in `.secrets.toml`.
    /// Required for bootstrap registration in non-dev deployments.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub setup_token_hash: Option<String>,
    /// Federation-style host for identity strings ("user@<instance_host>").
    /// Falls back to "localhost" when unset.  Used by wiki contributor
    /// tracking; does not affect anything else today.
    #[serde(default)]
    pub instance_host: Option<String>,
    /// Trusted reverse-proxy addresses (IPs or CIDR ranges, e.g.
    /// `["127.0.0.1", "10.0.0.0/8"]`). When Sakka runs behind a proxy, only
    /// requests whose peer is in this list have their `X-Forwarded-For`
    /// honoured to recover the real client IP for the firewall and audit log.
    /// Empty (the default) trusts no proxy — the firewall acts on the direct
    /// peer, correct for a directly-exposed instance. Set this whenever a
    /// reverse proxy terminates connections, or the firewall sees only the
    /// proxy's IP.
    #[serde(default)]
    pub trusted_proxies: Vec<String>,
    pub posts_per_page: Option<usize>,
    pub locale: Option<String>,
    pub date_format: Option<String>,
    #[serde(default)]
    pub headers: HeadersConfig,
    #[serde(default)]
    pub git: GitConfig,
    #[serde(default)]
    pub media: MediaConfig,
    #[serde(default)]
    pub hooks: HooksConfig,
    #[serde(default)]
    pub editor: EditorConfig,
    /// Default content license for posts (e.g. "CC-BY-4.0"). `None` = no license.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_license: Option<String>,
    /// Site icon filename (in media/). Used in og:image social cards.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Custom toolbar snippets. Each entry becomes a button in the editor toolbar.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub snippets: Vec<SnippetConfig>,
    /// OIDC / OAuth2 providers. Each entry becomes a "Sign in with X" button.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub oidc: Vec<OidcProviderConfig>,
    /// Default post visibility for this instance (DB-only, not set in sakka.toml).
    #[serde(default, skip_serializing)]
    pub default_visibility: Option<String>,
    /// Custom footer text (DB-only, not set in sakka.toml).
    #[serde(default, skip_serializing)]
    pub footer_text: Option<String>,
    /// Admin bar style: "floating" or "strip" (DB-only).
    #[serde(default, skip_serializing)]
    pub admin_bar_style: Option<String>,
    /// Show license footer on posts (DB-only). Defaults to true.
    #[serde(default = "default_true", skip_serializing)]
    pub show_license_footer: bool,
    /// Show license badge/icon in the license footer (DB-only). Defaults to true.
    #[serde(default = "default_true", skip_serializing)]
    pub show_license_badge: bool,
    /// Custom navigation links (DB-only, JSON deserialized).
    #[serde(default, skip_serializing)]
    pub nav_links: Vec<NavLink>,
    /// Standalone pages shown in navigation (DB-only, populated by builder).
    #[serde(default, skip_serializing)]
    pub nav_pages: Vec<NavLink>,
    /// Logo image URL, relative to /media/ (DB-only).
    #[serde(default, skip_serializing)]
    pub logo_url: String,
    /// Logo position: "left" (default) or "right" relative to site title.
    #[serde(default, skip_serializing)]
    pub logo_position: String,
    /// Logo display size: "small", "medium" (default), "large".
    #[serde(default, skip_serializing)]
    pub logo_size: String,
    /// Whether to show the site title text alongside the logo. Default true.
    #[serde(default = "default_true", skip_serializing)]
    pub show_title: bool,
    /// Security settings (e.g. allow_custom_js). Stored in sakka.toml.
    #[serde(default)]
    pub security: SecurityConfig,
    /// Error reporting config. Stored in sakka.toml.
    #[serde(default)]
    pub monitoring: MonitoringConfig,
    /// Server runtime config (e.g. dev_mode opt-in). Stored in sakka.toml.
    #[serde(default)]
    pub server: ServerConfig,
}

/// `[server]` section — runtime config for the HTTP server.
///
/// `dev_mode = true` opts the instance into the unauthenticated `__dev__`
/// admin fallback (see `engine/src/api/mod.rs::auth_middleware`). Without
/// it, a missing `api_token_hash` causes the server to refuse to start —
/// fail-closed semantics so a forgotten `sakka token generate` cannot
/// silently expose admin to the network.
#[derive(Debug, Deserialize, Serialize, Clone, Default)]
#[serde(default)]
pub struct ServerConfig {
    pub dev_mode: bool,
}

/// `[monitoring]` section — error reporting backend config.
#[derive(Debug, Deserialize, Serialize, Clone, Default)]
#[serde(default)]
pub struct MonitoringConfig {
    pub enabled: bool,
    pub dsn: String,
    pub environment: Option<String>,
    pub sample_rate: Option<f32>,
}

/// Security configuration. Stored in `[security]` section of sakka.toml.
#[derive(Debug, Deserialize, Serialize, Clone, Default)]
pub struct SecurityConfig {
    /// Allow custom JavaScript injection into rendered pages.
    /// Default: false. sakka.io hosted instances must keep this false.
    #[serde(default)]
    pub allow_custom_js: bool,
}

/// A custom toolbar snippet defined in `[[snippets]]` in sakka.toml.
#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct SnippetConfig {
    /// Button label shown in the toolbar.
    pub label: String,
    /// Carbon icon name without the `i-carbon-` prefix (e.g. "information").
    pub icon: Option<String>,
    /// Typst template string inserted into the editor.
    pub template: String,
    /// Cursor offset from insertion start. If absent, cursor goes to end.
    pub cursor: Option<usize>,
}

/// Configuration for a single OIDC / OAuth2 provider.
///
/// For standard OIDC providers (Google, Keycloak, Gitea, Authentik…):
/// set `issuer_url` and the endpoints are auto-discovered via the
/// `/.well-known/openid-configuration` document.
///
/// For non-OIDC OAuth2 providers (GitHub):
/// set `auth_url`, `token_url`, `userinfo_url` manually.
///
/// `client_secret` is stripped from `sakka.toml` and stored in `.secrets.toml`.
#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct OidcProviderConfig {
    /// Slug used in URLs, e.g. `"github"` → `GET /api/auth/oidc/start/github`.
    pub name: String,
    /// Human-readable label for the login button, e.g. `"GitHub"`.
    pub display_name: String,
    /// OIDC discovery URL, e.g. `"https://accounts.google.com"`.
    /// Endpoints are fetched from `{issuer_url}/.well-known/openid-configuration`.
    pub issuer_url: Option<String>,
    /// Authorization endpoint (required if `issuer_url` is absent).
    pub auth_url: Option<String>,
    /// Token endpoint (required if `issuer_url` is absent).
    pub token_url: Option<String>,
    /// Userinfo endpoint (required if `issuer_url` is absent).
    pub userinfo_url: Option<String>,
    /// OAuth2 scopes. Defaults to `["openid", "profile", "email"]`.
    pub scopes: Option<Vec<String>>,
    /// OAuth2 client ID (public, stays in `sakka.toml`).
    pub client_id: String,
    /// OAuth2 client secret (sensitive — stored in `.secrets.toml`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, Clone, Default)]
pub struct GitConfig {
    #[serde(default)]
    pub enabled: bool,
    pub remote_url: Option<String>,
    pub auth_method: Option<String>,
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    pub ssh_key_path: Option<String>,
}

/// Configurable HTTP security headers. All fields are optional:
/// - absent → sensible default is applied
/// - `""` (empty string) → header is disabled
/// - any value → used as-is
#[derive(Debug, Deserialize, Serialize, Clone, Default)]
pub struct HeadersConfig {
    pub content_security_policy: Option<String>,
    pub x_frame_options: Option<String>,
    pub cross_origin_opener_policy: Option<String>,
    pub x_content_type_options: Option<String>,
    pub referrer_policy: Option<String>,
    pub permissions_policy: Option<String>,
}

/// Configuration for a single named media storage backend.
#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct BackendConfig {
    /// Backend type: `"local"` or `"s3"`.
    #[serde(rename = "type")]
    pub backend_type: String,
    pub endpoint: Option<String>,
    pub bucket: Option<String>,
    pub region: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secret_key: Option<String>,
    pub public_url: Option<String>,
    #[serde(default)]
    pub path_style: bool,
}

/// How aggressively to confine the media render/transcode subprocesses
/// (ffmpeg, avifenc, cjxl, ffprobe, blender). Each external tool runs on
/// untrusted, user-supplied bytes; confinement (landlock + resource limits +
/// a scrubbed environment on Linux) limits the blast radius of a malicious
/// input that exploits a decoder/parser bug.
///
/// Wire format (`sakka.toml` `[media] sandbox = "..."` and the worker's
/// `--sandbox` flag): `"enforced"`, `"best-effort"`, `"off"`.
///
/// This type lives in `sakka-content` (not `sakka-media`) because
/// [`MediaConfig`] embeds it and `sakka-media` already depends on
/// `sakka-content` — the reverse dependency would be a cycle. `sakka-media`
/// re-exports it as `sakka_media::convert::confine::SandboxMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SandboxMode {
    /// Confine, and REFUSE to run the tool if the kernel cannot establish the
    /// sandbox (fail closed). The default on Linux and the worker default —
    /// the render worker is the top threat surface.
    Enforced,
    /// Confine when the kernel supports it; otherwise run unconfined with a
    /// warning (fail open). For old kernels that must still process media.
    BestEffort,
    /// No confinement — run the tool as an ordinary child process. The default
    /// off Linux: confinement is Linux-only by design (production runs on Linux;
    /// other platforms are dev environments processing trusted local media), so
    /// non-Linux development is never blocked.
    Off,
}

// NOT derivable: the default is platform-conditional (a `#[derive(Default)]`
// would pick one variant for every target, losing the Linux-closed default).
#[allow(clippy::derivable_impls)]
impl Default for SandboxMode {
    fn default() -> Self {
        // Linux is the only platform with a confinement mechanism wired up in
        // this build, so it defaults closed. Other platforms default to Off so
        // local development is not blocked by a sandbox that cannot be built.
        #[cfg(target_os = "linux")]
        {
            SandboxMode::Enforced
        }
        #[cfg(not(target_os = "linux"))]
        {
            SandboxMode::Off
        }
    }
}

impl SandboxMode {
    /// The canonical lowercase string form (matches the serde wire format).
    pub fn as_str(self) -> &'static str {
        match self {
            SandboxMode::Enforced => "enforced",
            SandboxMode::BestEffort => "best-effort",
            SandboxMode::Off => "off",
        }
    }
}

impl std::fmt::Display for SandboxMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for SandboxMode {
    type Err = String;

    /// Parse the worker's `--sandbox` value. Accepts the canonical forms plus a
    /// few obvious aliases; anything else is a hard error (fail closed on typos).
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "enforced" => Ok(SandboxMode::Enforced),
            "best-effort" | "besteffort" | "best_effort" => Ok(SandboxMode::BestEffort),
            "off" | "none" | "disabled" => Ok(SandboxMode::Off),
            other => Err(format!(
                "invalid sandbox mode '{other}' (expected 'enforced', 'best-effort', or 'off')"
            )),
        }
    }
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct MediaConfig {
    /// Legacy single-backend type (kept for backward compat).
    #[serde(default = "default_media_backend")]
    pub backend: String,
    pub endpoint: Option<String>,
    pub bucket: Option<String>,
    pub region: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secret_key: Option<String>,
    pub public_url: Option<String>,
    #[serde(default)]
    pub path_style: bool,
    /// Named backends. When present and non-empty, these take precedence over the
    /// flat fields above. Each key is a backend name (e.g. "local", "wasabi").
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub backends: HashMap<String, BackendConfig>,
    /// Global ceiling (bytes) on the regenerable variant cache — the
    /// `.variants/` outputs (avif/webp/jxl/mp4/av1/thumbnails/blender frames).
    /// When the total exceeds this high-water mark, the oldest variants are
    /// evicted (by mtime) down to 90% of it. Variants regenerate from the
    /// original media, so eviction is safe; originals are never touched.
    /// `0` (the default) means UNLIMITED — no ceiling — so existing installs
    /// keep their current behaviour and never start evicting unexpectedly.
    /// Enforced only by the local filesystem backend; remote (S3) backends
    /// ignore it for now.
    #[serde(default)]
    pub variant_cache_max_bytes: u64,
    /// Confinement policy for the render/transcode subprocesses (ffmpeg,
    /// avifenc, cjxl, ffprobe, blender). See [`SandboxMode`]. Absent →
    /// `SandboxMode::default()` (Enforced on Linux, Off elsewhere).
    #[serde(default)]
    pub sandbox: SandboxMode,
}

#[derive(Debug, Deserialize, Serialize, Clone, Default)]
pub struct HooksConfig {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pre_build: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub post_build: Vec<String>,
}

fn default_media_backend() -> String {
    "local".into()
}

impl BackendConfig {
    /// Return the base URL prefix for media files on this backend.
    pub fn base_url(&self) -> String {
        if self.backend_type == "s3" {
            self.public_url
                .as_deref()
                .unwrap_or("/media")
                .trim_end_matches('/')
                .to_string()
        } else {
            "/media".to_string()
        }
    }
}

impl MediaConfig {
    /// Return the base URL prefix for media files on the default backend.
    ///
    /// - Local backend → `/media`
    /// - S3 backend → the configured `public_url` (falls back to `/media`)
    pub fn base_url(&self) -> String {
        let backends = self.resolved_backends();
        let default_name = self.default_backend_name();
        if let Some(b) = backends.get(default_name) {
            b.base_url()
        } else {
            "/media".to_string()
        }
    }

    /// Return the base URL for a specific named backend.
    pub fn backend_base_url(&self, name: &str) -> String {
        let backends = self.resolved_backends();
        if let Some(b) = backends.get(name) {
            b.base_url()
        } else {
            "/media".to_string()
        }
    }

    /// Resolve the effective set of named backends.
    ///
    /// If `backends` map is present and non-empty, returns it.
    /// Otherwise, synthesizes a single entry from the legacy flat fields.
    pub fn resolved_backends(&self) -> HashMap<String, BackendConfig> {
        if !self.backends.is_empty() {
            return self.backends.clone();
        }
        let mut map = HashMap::new();
        map.insert(
            self.backend.clone(),
            BackendConfig {
                backend_type: self.backend.clone(),
                endpoint: self.endpoint.clone(),
                bucket: self.bucket.clone(),
                region: self.region.clone(),
                access_key: self.access_key.clone(),
                secret_key: self.secret_key.clone(),
                public_url: self.public_url.clone(),
                path_style: self.path_style,
            },
        );
        map
    }

    /// Return the name of the default backend (first in the map, or the legacy name).
    pub fn default_backend_name(&self) -> &str {
        if !self.backends.is_empty() {
            // Prefer "local" if it exists, otherwise take the first key alphabetically
            if self.backends.contains_key("local") {
                return "local";
            }
            // HashMap iteration order is not guaranteed, so sort for determinism
            if let Some(name) = self.backends.keys().min() {
                return name;
            }
        }
        &self.backend
    }
}

impl Default for MediaConfig {
    fn default() -> Self {
        Self {
            backend: default_media_backend(),
            endpoint: None,
            bucket: None,
            region: None,
            access_key: None,
            secret_key: None,
            public_url: None,
            path_style: false,
            backends: HashMap::new(),
            variant_cache_max_bytes: 0,
            sandbox: SandboxMode::default(),
        }
    }
}

/// Editor feature flags — stored in `[editor]` in sakka.toml.
///
/// The path to the tinymist binary is intentionally NOT configurable from
/// this file: `sakka.toml` is writable by the runtime user, so any setting
/// here would let a low-privilege caller with write access (or the LSP
/// write primitive) point spawning at an arbitrary binary. The operator
/// controls the path via the `SAKKA_TINYMIST_PATH` env var instead, or
/// relies on `PATH` resolution.
#[derive(Debug, Deserialize, Serialize, Clone, JsonSchema)]
pub struct EditorConfig {
    /// Enable Tinymist LSP for real-time diagnostics and smart
    /// autocomplete. Requires tinymist in PATH.
    #[serde(default = "default_true")]
    pub tinymist_lsp: bool,
}

fn default_true() -> bool {
    true
}

impl Default for EditorConfig {
    fn default() -> Self {
        Self { tinymist_lsp: true }
    }
}

/// DB-sourced overrides for mutable site settings.
/// Used by the build pipeline to overlay DB values onto TOML config.
/// Fields are `None` when no DB value is set (empty string stored in DB).
#[derive(Debug, Clone, Default)]
pub struct SiteOverrides {
    pub title:          Option<String>,
    pub description:    Option<String>,
    pub default_theme:  Option<String>,
    pub locale:         Option<String>,
    pub date_format:    Option<String>,
    pub posts_per_page:  Option<usize>,
    pub default_license:     Option<String>,
    pub default_visibility:  Option<String>,
    pub footer_text:         Option<String>,
    pub admin_bar_style: Option<String>,
    pub homepage_theme:  Option<String>,
    pub show_license_footer: Option<bool>,
    pub show_license_badge:  Option<bool>,
    pub nav_links:           Option<Vec<NavLink>>,
    /// Logo image URL (relative to /media/). Empty = no logo.
    pub logo_url:         Option<String>,
    /// Logo position relative to title: "left" (default) or "right".
    pub logo_position:    Option<String>,
    /// Logo size: "small" (24px), "medium" (32px, default), or "large" (48px).
    pub logo_size:        Option<String>,
    /// Whether to show the site title text alongside the logo. Default true.
    pub show_title:       Option<bool>,
}

/// API-safe projection of SiteConfig. Has no token field at all —
/// the compiler prevents accidental token leakage.
#[derive(Debug, Serialize, Clone, JsonSchema)]
pub struct SiteConfigPublic {
    pub title: String,
    pub base_url: String,
    pub description: Option<String>,
    pub default_theme: Option<String>,
    pub posts_per_page: Option<usize>,
    pub locale: Option<String>,
    pub date_format: Option<String>,
    pub default_license: Option<String>,
    pub default_visibility: Option<String>,
    pub editor: EditorConfig,
    pub allow_custom_js: bool,
    pub show_license_footer: bool,
    pub show_license_badge: bool,
}

impl From<&SiteConfig> for SiteConfigPublic {
    fn from(c: &SiteConfig) -> Self {
        SiteConfigPublic {
            title: c.title.clone(),
            base_url: c.base_url.clone(),
            description: c.description.clone(),
            default_theme: c.default_theme.clone(),
            posts_per_page: c.posts_per_page,
            locale: c.locale.clone(),
            date_format: c.date_format.clone(),
            default_license: c.default_license.clone(),
            default_visibility: c.default_visibility.clone(),
            editor: c.editor.clone(),
            allow_custom_js: c.security.allow_custom_js,
            show_license_footer: c.show_license_footer,
            show_license_badge: c.show_license_badge,
        }
    }
}

/// Per-backend secrets stored in `.secrets.toml` under `[media.backends.<name>]`.
#[derive(Debug, Deserialize, Serialize, Clone, Default)]
pub struct MediaBackendSecrets {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secret_key: Option<String>,
}

impl MediaBackendSecrets {
    pub fn is_empty(&self) -> bool {
        self.access_key.is_none() && self.secret_key.is_none()
    }
}

/// Secrets that should live in `.secrets.toml` (gitignored), not `sakka.toml`.
#[derive(Debug, Deserialize, Serialize, Clone, Default)]
pub struct SecretsConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_token_hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub setup_token_hash: Option<String>,
    #[serde(default, skip_serializing_if = "GitSecrets::is_empty")]
    pub git: GitSecrets,
    #[serde(default, skip_serializing_if = "MediaSecrets::is_empty")]
    pub media: MediaSecrets,
    /// Per-provider client secrets. Matched by `name` when loading.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub oidc: Vec<OidcSecretsEntry>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct OidcSecretsEntry {
    pub name: String,
    pub client_secret: String,
}

#[derive(Debug, Deserialize, Serialize, Clone, Default)]
pub struct GitSecrets {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, Clone, Default)]
pub struct MediaSecrets {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secret_key: Option<String>,
    /// Per-named-backend secrets.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub backends: HashMap<String, MediaBackendSecrets>,
}

impl GitSecrets {
    pub fn is_empty(&self) -> bool {
        self.token.is_none()
    }
}

impl MediaSecrets {
    pub fn is_empty(&self) -> bool {
        self.access_key.is_none() && self.secret_key.is_none() && self.backends.is_empty()
    }
}

impl SecretsConfig {
    fn is_empty(&self) -> bool {
        self.api_token_hash.is_none()
            && self.setup_token_hash.is_none()
            && self.git.is_empty()
            && self.media.is_empty()
            && self.oidc.is_empty()
    }

    fn apply_to(&self, config: &mut SiteConfig) {
        if self.api_token_hash.is_some() {
            config.api_token_hash = self.api_token_hash.clone();
        }
        if self.setup_token_hash.is_some() {
            config.setup_token_hash = self.setup_token_hash.clone();
        }
        if self.git.token.is_some() {
            config.git.token = self.git.token.clone();
        }
        // Legacy flat media secrets
        if self.media.access_key.is_some() {
            config.media.access_key = self.media.access_key.clone();
        }
        if self.media.secret_key.is_some() {
            config.media.secret_key = self.media.secret_key.clone();
        }
        // Per-named-backend secrets
        for (name, secrets) in &self.media.backends {
            if let Some(backend) = config.media.backends.get_mut(name) {
                if secrets.access_key.is_some() {
                    backend.access_key = secrets.access_key.clone();
                }
                if secrets.secret_key.is_some() {
                    backend.secret_key = secrets.secret_key.clone();
                }
            }
        }
        // Merge OIDC client_secret by provider name
        for entry in &self.oidc {
            if let Some(provider) = config.oidc.iter_mut().find(|p| p.name == entry.name) {
                provider.client_secret = Some(entry.client_secret.clone());
            }
        }
    }

    fn from_config(config: &SiteConfig) -> Self {
        let oidc = config.oidc.iter()
            .filter_map(|p| p.client_secret.as_ref().map(|s| OidcSecretsEntry {
                name: p.name.clone(),
                client_secret: s.clone(),
            }))
            .collect();
        // Extract per-backend secrets
        let backend_secrets: HashMap<String, MediaBackendSecrets> = config.media.backends.iter()
            .filter_map(|(name, b)| {
                let s = MediaBackendSecrets {
                    access_key: b.access_key.clone(),
                    secret_key: b.secret_key.clone(),
                };
                if s.is_empty() { None } else { Some((name.clone(), s)) }
            })
            .collect();
        SecretsConfig {
            api_token_hash: config.api_token_hash.clone(),
            setup_token_hash: config.setup_token_hash.clone(),
            git: GitSecrets {
                token: config.git.token.clone(),
            },
            media: MediaSecrets {
                access_key: config.media.access_key.clone(),
                secret_key: config.media.secret_key.clone(),
                backends: backend_secrets,
            },
            oidc,
        }
    }
}

impl SiteConfig {
    /// Load config from `sakka.toml`, overlaying secrets from `.secrets.toml`.
    pub fn load(project_dir: &Path) -> Result<Self> {
        let path = project_dir.join("sakka.toml");
        let content = std::fs::read_to_string(&path)
            .with_context(|| format!("Failed to read {}", path.display()))?;
        let mut config: SiteConfig = toml::from_str(&content)?;

        // Overlay secrets from .secrets.toml (if it exists)
        let secrets_path = project_dir.join(".secrets.toml");
        if let Ok(secrets_content) = std::fs::read_to_string(&secrets_path)
            && let Ok(secrets) = toml::from_str::<SecretsConfig>(&secrets_content) {
                secrets.apply_to(&mut config);
            }

        Ok(config)
    }

    /// Save config: non-secret fields → `sakka.toml`, secrets → `.secrets.toml`.
    pub fn save(&self, project_dir: &Path) -> Result<()> {
        let secrets = SecretsConfig::from_config(self);

        // Strip secrets before writing sakka.toml
        let mut public_config = self.clone();
        public_config.api_token_hash = None;
        public_config.setup_token_hash = None;
        public_config.git.token = None;
        public_config.media.access_key = None;
        public_config.media.secret_key = None;
        for backend in public_config.media.backends.values_mut() {
            backend.access_key = None;
            backend.secret_key = None;
        }
        for provider in &mut public_config.oidc {
            provider.client_secret = None;
        }

        let toml_str = toml::to_string_pretty(&public_config)?;
        std::fs::write(project_dir.join("sakka.toml"), toml_str)?;

        // Write secrets to .secrets.toml
        let secrets_path = project_dir.join(".secrets.toml");
        if !secrets.is_empty() {
            let secrets_str = toml::to_string_pretty(&secrets)?;
            std::fs::write(&secrets_path, secrets_str)?;
        } else if secrets_path.exists() {
            std::fs::remove_file(&secrets_path)?;
        }

        Ok(())
    }

    pub fn theme(&self) -> &str {
        match self.default_theme.as_deref() {
            Some("default") | None | Some("") => "vanilla-base",
            Some(t) => t,
        }
    }

    /// Theme for the homepage. Falls back to default_theme → "vanilla-base".
    pub fn home_theme(&self) -> &str {
        self.homepage_theme.as_deref()
            .unwrap_or_else(|| self.theme())
    }

    pub fn per_page(&self) -> usize {
        self.posts_per_page.unwrap_or(10)
    }

    /// Overlay mutable site settings from the DB onto this config.
    /// Only applies `Some` values; `None` means "keep TOML value".
    pub fn apply_overrides(&mut self, o: &SiteOverrides) {
        if let Some(v) = &o.title         { self.title         = v.clone(); }
        if let Some(v) = &o.description   { self.description   = Some(v.clone()); }
        if let Some(v) = &o.default_theme { self.default_theme = Some(v.clone()); }
        if let Some(v) = &o.locale        { self.locale        = Some(v.clone()); }
        if let Some(v) = &o.date_format   { self.date_format   = Some(v.clone()); }
        if let Some(v) = o.posts_per_page  { self.posts_per_page  = Some(v); }
        if let Some(v) = &o.default_license { self.default_license = Some(v.clone()); }
        if let Some(v) = &o.footer_text      { self.footer_text      = Some(v.clone()); }
        if let Some(v) = &o.admin_bar_style  { self.admin_bar_style  = Some(v.clone()); }
        if let Some(v) = &o.homepage_theme   { self.homepage_theme   = Some(v.clone()); }
        if let Some(v) = o.show_license_footer { self.show_license_footer = v; }
        if let Some(v) = o.show_license_badge  { self.show_license_badge  = v; }
        if let Some(v) = &o.nav_links          { self.nav_links = v.clone(); }
        if let Some(v) = &o.logo_url          { self.logo_url = v.clone(); }
        if let Some(v) = &o.logo_position     { self.logo_position = v.clone(); }
        if let Some(v) = &o.logo_size         { self.logo_size = v.clone(); }
        if let Some(v) = o.show_title         { self.show_title = v; }
    }
}

#[cfg(test)]
mod tests {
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
        backends.insert("local".to_string(), BackendConfig {
            backend_type: "local".into(),
            endpoint: None, bucket: None, region: None,
            access_key: None, secret_key: None, public_url: None,
            path_style: false,
        });
        backends.insert("wasabi".to_string(), BackendConfig {
            backend_type: "s3".into(),
            endpoint: Some("https://s3.wasabi.com".into()),
            bucket: Some("mybucket".into()),
            region: Some("us-east-1".into()),
            access_key: None, secret_key: None,
            public_url: Some("https://cdn.wasabi.com".into()),
            path_style: false,
        });
        let config = MediaConfig { backends, ..MediaConfig::default() };
        let resolved = config.resolved_backends();
        assert_eq!(resolved.len(), 2);
        assert!(resolved.contains_key("local"));
        assert!(resolved.contains_key("wasabi"));
    }

    #[test]
    fn default_backend_name_prefers_local() {
        let mut backends = HashMap::new();
        backends.insert("wasabi".to_string(), BackendConfig {
            backend_type: "s3".into(),
            endpoint: None, bucket: None, region: None,
            access_key: None, secret_key: None, public_url: None,
            path_style: false,
        });
        backends.insert("local".to_string(), BackendConfig {
            backend_type: "local".into(),
            endpoint: None, bucket: None, region: None,
            access_key: None, secret_key: None, public_url: None,
            path_style: false,
        });
        let config = MediaConfig { backends, ..MediaConfig::default() };
        assert_eq!(config.default_backend_name(), "local");
    }

    #[test]
    fn default_backend_name_falls_back_alphabetically() {
        let mut backends = HashMap::new();
        backends.insert("wasabi".to_string(), BackendConfig {
            backend_type: "s3".into(),
            endpoint: None, bucket: None, region: None,
            access_key: None, secret_key: None, public_url: None,
            path_style: false,
        });
        backends.insert("archive".to_string(), BackendConfig {
            backend_type: "s3".into(),
            endpoint: None, bucket: None, region: None,
            access_key: None, secret_key: None, public_url: None,
            path_style: false,
        });
        let config = MediaConfig { backends, ..MediaConfig::default() };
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
        backends.insert("cdn".to_string(), BackendConfig {
            backend_type: "s3".into(),
            endpoint: None, bucket: None, region: None,
            access_key: None, secret_key: None,
            public_url: Some("https://cdn.example.com/".into()),
            path_style: false,
        });
        let config = MediaConfig { backends, ..MediaConfig::default() };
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
            assert_eq!(serde_json::to_string(&mode).unwrap(), wire, "serialize {mode:?}");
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
        assert_eq!("enforced".parse::<SandboxMode>().unwrap(), SandboxMode::Enforced);
        assert_eq!("best-effort".parse::<SandboxMode>().unwrap(), SandboxMode::BestEffort);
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
                    m.insert("wasabi".to_string(), BackendConfig {
                        backend_type: "s3".into(),
                        endpoint: Some("https://s3.wasabi.com".into()),
                        bucket: Some("b".into()),
                        region: None,
                        access_key: None,
                        secret_key: None,
                        public_url: Some("https://cdn.wasabi.com".into()),
                        path_style: false,
                    });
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
        backend_secrets.insert("wasabi".to_string(), MediaBackendSecrets {
            access_key: Some("AKIA_TEST".into()),
            secret_key: Some("SECRET_TEST".into()),
        });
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
}
