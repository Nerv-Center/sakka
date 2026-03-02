use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct SiteConfig {
    pub title: String,
    pub base_url: String,
    pub description: Option<String>,
    pub default_theme: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_token_hash: Option<String>,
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

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct MediaConfig {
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
        }
    }
}

/// Editor feature flags — stored in `[editor]` in sakka.toml.
/// Both flags default to `true`; users can opt out via the Editor
/// settings tab (e.g. on low-memory machines or if they prefer the
/// simpler server-side experience).
#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct EditorConfig {
    /// Enable typst.ts WASM preview in the editor (Part A, Phase 7).
    /// When false the editor falls back to server-side preview.
    #[serde(default = "default_true")]
    pub wasm_preview: bool,
    /// Enable Tinymist LSP for real-time diagnostics and smart
    /// autocomplete (Part B, Phase 7). Requires tinymist in PATH.
    #[serde(default = "default_true")]
    pub tinymist_lsp: bool,
    /// Override the path to the tinymist binary. Auto-detected from
    /// PATH if omitted.
    pub tinymist_path: Option<String>,
}

fn default_true() -> bool {
    true
}

impl Default for EditorConfig {
    fn default() -> Self {
        Self {
            wasm_preview: true,
            tinymist_lsp: true,
            tinymist_path: None,
        }
    }
}

/// API-safe projection of SiteConfig. Has no token field at all —
/// the compiler prevents accidental token leakage.
#[derive(Debug, Serialize, Clone)]
pub struct SiteConfigPublic {
    pub title: String,
    pub base_url: String,
    pub description: Option<String>,
    pub default_theme: Option<String>,
    pub posts_per_page: Option<usize>,
    pub locale: Option<String>,
    pub date_format: Option<String>,
    pub editor: EditorConfig,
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
            editor: c.editor.clone(),
        }
    }
}

/// Secrets that should live in `.secrets.toml` (gitignored), not `sakka.toml`.
#[derive(Debug, Deserialize, Serialize, Clone, Default)]
pub struct SecretsConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_token_hash: Option<String>,
    #[serde(default, skip_serializing_if = "GitSecrets::is_empty")]
    pub git: GitSecrets,
    #[serde(default, skip_serializing_if = "MediaSecrets::is_empty")]
    pub media: MediaSecrets,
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
}

impl GitSecrets {
    pub fn is_empty(&self) -> bool {
        self.token.is_none()
    }
}

impl MediaSecrets {
    pub fn is_empty(&self) -> bool {
        self.access_key.is_none() && self.secret_key.is_none()
    }
}

impl SecretsConfig {
    fn is_empty(&self) -> bool {
        self.api_token_hash.is_none()
            && self.git.is_empty()
            && self.media.is_empty()
    }

    fn apply_to(&self, config: &mut SiteConfig) {
        if self.api_token_hash.is_some() {
            config.api_token_hash = self.api_token_hash.clone();
        }
        if self.git.token.is_some() {
            config.git.token = self.git.token.clone();
        }
        if self.media.access_key.is_some() {
            config.media.access_key = self.media.access_key.clone();
        }
        if self.media.secret_key.is_some() {
            config.media.secret_key = self.media.secret_key.clone();
        }
    }

    fn from_config(config: &SiteConfig) -> Self {
        SecretsConfig {
            api_token_hash: config.api_token_hash.clone(),
            git: GitSecrets {
                token: config.git.token.clone(),
            },
            media: MediaSecrets {
                access_key: config.media.access_key.clone(),
                secret_key: config.media.secret_key.clone(),
            },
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
        if let Ok(secrets_content) = std::fs::read_to_string(&secrets_path) {
            if let Ok(secrets) = toml::from_str::<SecretsConfig>(&secrets_content) {
                secrets.apply_to(&mut config);
            }
        }

        Ok(config)
    }

    /// Save config: non-secret fields → `sakka.toml`, secrets → `.secrets.toml`.
    pub fn save(&self, project_dir: &Path) -> Result<()> {
        let secrets = SecretsConfig::from_config(self);

        // Strip secrets before writing sakka.toml
        let mut public_config = self.clone();
        public_config.api_token_hash = None;
        public_config.git.token = None;
        public_config.media.access_key = None;
        public_config.media.secret_key = None;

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
        self.default_theme.as_deref().unwrap_or("default")
    }

    pub fn per_page(&self) -> usize {
        self.posts_per_page.unwrap_or(10)
    }
}
