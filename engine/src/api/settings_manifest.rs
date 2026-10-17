//! Declarative settings manifest: the single source of truth for every
//! instance/space/user-scoped setting — its key, storage backend, value
//! type, and access flags.
//!
//! This module is dependency-free (no axum/db, just `serde_json`) so both
//! the manifest data and its `validate_patch` validation engine can be unit
//! tested in isolation. Future endpoint handlers wrap `validate_patch` with
//! the axum/db plumbing that actually persists a value; a separate codegen
//! pipeline consumes the manifest data to emit the frontend's typed client.
//! A setting that isn't declared here doesn't exist to the scoped settings
//! API — the class of bug where a control silently drops its value on save
//! (hand-maintained parallel lists falling out of sync) becomes
//! unrepresentable by construction rather than a matter of remembering to
//! update every call site.
//!
//! Covers all three scopes: instance (site-wide defaults), space (per-space
//! overrides, three of which inherit an instance default when unset), and
//! user (per-user editor/appearance preferences).

/// Which axis of the product a setting belongs to. Determines which store
/// backs the value and who may read/write it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingScope {
    /// An instance-wide default.
    Instance,
    /// A per-space override.
    Space,
    /// A per-user preference.
    User,
}

/// The physical storage backend a setting's value lives in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Store {
    /// The instance key/value settings table.
    Kv,
    /// `sakka.toml` — process config read at startup; changes need a
    /// restart to take effect (see `SettingFlag::RestartRequired`).
    Toml,
    /// A typed column on the `spaces` table.
    SpaceColumn,
    /// A typed column on the per-user preferences table.
    UserPref,
}

/// The shape a setting's value takes, and the constraints its type implies.
#[derive(Debug, Clone, Copy)]
pub enum SettingType {
    Bool,
    /// Unsigned integer; inclusive upper bound (lower bound is always 0).
    UInt {
        max: u64,
    },
    Int,
    /// Floating point; inclusive bounds on both ends.
    Float {
        min: f64,
        max: f64,
    },
    Str,
    /// One of a fixed set of string values.
    Enum {
        allowed: &'static [&'static str],
    },
    /// A JSON-shaped value; further constraints (if any) live in
    /// `SettingDef::validate`.
    Json,
}

/// Access/behavior flags orthogonal to a setting's type and storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingFlag {
    /// Write-only: never returned by a GET, always excluded from exports.
    Secret,
    /// Changing this value has no effect until the process restarts.
    RestartRequired,
    /// Only visible/settable to an authenticated admin — anonymous callers
    /// never see even a default value (fingerprinting risk).
    AdminPrivate,
    /// Not exposed through any settings API — server-managed only.
    Internal,
    /// Must always hold a value; clearing it is rejected.
    Required,
    /// A space presentation field governed by the per-space customization
    /// delegation policy.
    Presentation,
}

/// One declared setting: its key, scope, storage, type, and access rules.
///
/// `SettingDef` values only ever exist as `const`/`static` data (see
/// `MANIFEST`) — there's no runtime construction path, so every field is
/// `'static`.
#[derive(Debug, Clone, Copy)]
pub struct SettingDef {
    /// Canonical dotted key, e.g. `"site.title"`. Stable API surface —
    /// renaming a key here is a breaking change for its store scope.
    pub key: &'static str,
    pub scope: SettingScope,
    /// UI grouping only; has no bearing on storage or validation.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Read by the test-built frontend metadata exporter"
        )
    )]
    pub section: &'static str,
    pub ty: SettingType,
    pub flags: &'static [SettingFlag],
    pub store: Store,
    /// The pre-manifest field name this key replaces, if any — lets a
    /// one-time migration gate assert every legacy key survived the move.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Read by the metadata exporter and migration parity tests"
        )
    )]
    pub legacy_field: Option<&'static str>,
    /// For space-scope keys only: the instance key this setting inherits
    /// from when no space-level override is set.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Read by the metadata exporter and inheritance parity tests"
        )
    )]
    pub inherits_instance: Option<&'static str>,
    /// Extra validation beyond what `ty` alone expresses (e.g. "is this
    /// string valid JSON matching a particular shape").
    pub validate: Option<fn(&serde_json::Value) -> Result<(), String>>,
}

impl SettingDef {
    /// Whether this setting carries a given access/behavior flag.
    pub fn has(&self, f: SettingFlag) -> bool {
        self.flags.contains(&f)
    }
}

/// Look up a manifest entry by scope and key.
///
/// `O(n)` linear scan — the manifest is small (tens of entries, growing to
/// low hundreds) and lookups aren't a hot path, so a `HashMap` index would
/// be premature.
pub fn find(scope: SettingScope, key: &str) -> Option<&'static SettingDef> {
    MANIFEST.iter().find(|d| d.scope == scope && d.key == key)
}

/// Default field values for a one-line manifest entry — combined with
/// struct-update syntax (`..BASE`) so each row below only spells out what
/// differs from an instance-scope, `Str`-typed, unflagged, KV-stored
/// setting.
const BASE: SettingDef = SettingDef {
    key: "",
    scope: SettingScope::Instance,
    section: "general",
    ty: SettingType::Str,
    flags: &[],
    store: Store::Kv,
    legacy_field: None,
    inherits_instance: None,
    validate: None,
};

/// Validates `site.custom_snippets` / `site.nav_links`: the stored string
/// must itself be a JSON-encoded array — matches the current
/// `update_settings` handling, which `serde_json::from_str`s the payload
/// into a `Vec<serde_json::Value>` before persisting it.
fn json_array(v: &serde_json::Value) -> Result<(), String> {
    let s = v.as_str().ok_or("expected a JSON-encoded string")?;
    let parsed: serde_json::Value =
        serde_json::from_str(s).map_err(|e| format!("invalid JSON: {e}"))?;
    if !parsed.is_array() {
        return Err("expected a JSON array".into());
    }
    Ok(())
}

/// Validates `security.mac_config` (instance scope): the stored string must
/// deserialize as a `sakka_auth::mac::MacConfig` — the same parse the
/// WAN-MFA floor runs against this key's value on every login
/// (`sakka_db::mac::load_config`, consumed by `enforce_admin_wan_mfa` in
/// `engine/src/api/auth.rs`). A malformed value must be rejected at write
/// time rather than silently discovered at the next login attempt. Ported
/// verbatim from the write-only secrets endpoint's inline check
/// (`put_instance_secret` in `settings_scoped.rs`, before this key moved off
/// `Secret`): the error is a bare, sanitized "invalid mac_config JSON" — no
/// serde parse detail, which would otherwise echo fragments of the
/// submitted JSON back to the caller.
fn mac_config(v: &serde_json::Value) -> Result<(), String> {
    let s = v.as_str().ok_or("expected a JSON-encoded string")?;
    serde_json::from_str::<sakka_auth::mac::MacConfig>(s)
        .map(|_| ())
        .map_err(|_| "invalid mac_config JSON".to_string())
}

// ── Space-scope field validators ────────────────────────────────────────
//
// `spaces.rs`'s legacy `update()`/`update_settings` handlers ran these same
// checks inline before persisting a space row. They're pure (no `state`, no
// cross-field context — unlike `settings_scoped.rs`'s `check_crawler_cross_field`,
// which needs a loaded setting and so lives in the apply layer instead), so
// they belong here as ordinary manifest `validate` hooks: the single path
// every space-scope write goes through (`validate_patch`), rather than logic
// a handler could forget to call.

/// Pure path-traversal / shape check for a media filename (e.g. `photo.jpg`
/// or `space/photo.jpg`) — rejects empty strings, path traversal, null
/// bytes, backslashes, and values without a file extension. Shared by
/// `mod.rs`'s `validate_media_filename` (the `ApiError`-flavored wrapper
/// every media upload/rename/cover-set call site uses) and this manifest's
/// own `cover`/`cover_video` validate hook below, so there is exactly one
/// place that knows which filenames are safe rather than two independently
/// -maintained copies of a path-traversal check. Lives here (not `mod.rs`)
/// because this module is dependency-free (no axum/`ApiError`) by design —
/// `mod.rs` delegates to it, not the other way around.
pub(crate) fn is_safe_media_filename(s: &str) -> bool {
    !s.is_empty()
        && !s.contains('\0')
        && !s.contains('\\')
        && !s.contains("..")
        && !s.starts_with('/')
        && s.contains('.')
        && s.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
}

/// Validates `cover`/`cover_video` (space scope): a non-empty value must
/// pass `is_safe_media_filename`. An empty string is a no-op — space scope's
/// clear-to-inherit convention — matching the legacy handlers'
/// `if !cover.is_empty() { validate_media_filename(&cover)?; }` guard, which
/// never called the check at all for an empty value.
fn media_filename(v: &serde_json::Value) -> Result<(), String> {
    let s = v.as_str().ok_or("expected a string")?;
    if s.is_empty() || is_safe_media_filename(s) {
        Ok(())
    } else {
        Err(format!("invalid media filename: '{s}'"))
    }
}

/// Validates `card_label` (space scope): 40 characters or fewer. Ported from
/// `spaces.rs`'s legacy `check_card_identity`.
fn card_label(v: &serde_json::Value) -> Result<(), String> {
    let s = v.as_str().ok_or("expected a string")?;
    if s.chars().count() > 40 {
        Err("card_label must be 40 characters or fewer".to_string())
    } else {
        Ok(())
    }
}

/// Validates `accent_color` (space scope): empty (clear) or a 3/6-digit hex
/// color led by `#`. Ported from `spaces.rs`'s legacy `check_card_identity`.
fn accent_color(v: &serde_json::Value) -> Result<(), String> {
    let s = v.as_str().ok_or("expected a string")?;
    if s.is_empty() {
        return Ok(());
    }
    let ok = s
        .strip_prefix('#')
        .filter(|h| h.len() == 3 || h.len() == 6)
        .is_some_and(|h| h.chars().all(|c| c.is_ascii_hexdigit()));
    if ok {
        Ok(())
    } else {
        Err("accent_color must be a hex color like #21bc6b".to_string())
    }
}

/// Validates `card_source` (space scope): empty (clear) or a known
/// `CARD_SOURCES` catalog value. Ported from `spaces.rs`'s legacy
/// `check_card_source`.
fn card_source(v: &serde_json::Value) -> Result<(), String> {
    let s = v.as_str().ok_or("expected a string")?;
    if s.is_empty() || sakka_content::content::space::CARD_SOURCES.contains(&s) {
        Ok(())
    } else {
        Err("card_source must be one of: auto, og, video, animation".to_string())
    }
}

/// Validates `card_animation` (space scope): empty (clear) or a known
/// `CARD_ANIMATIONS` catalog value. Ported from `spaces.rs`'s legacy
/// `check_card_source`.
fn card_animation(v: &serde_json::Value) -> Result<(), String> {
    let s = v.as_str().ok_or("expected a string")?;
    if s.is_empty() || sakka_content::content::space::CARD_ANIMATIONS.contains(&s) {
        Ok(())
    } else {
        Err("card_animation is not a known animation".to_string())
    }
}

/// Validates `sections` (space scope): the stored string must deserialize
/// into a `Vec<Section>` that passes the engine's own `validate_sections`
/// (known section types, in-range allocation props) — not just "is this
/// JSON-encoded array" (`json_array`'s shape-only check, still used by the
/// unrelated instance-scope `site.custom_snippets`/`site.nav_links` keys).
/// Ported from `spaces.rs`'s legacy `check_sections`, so the scoped PATCH
/// endpoint can't persist a `sections_json` blob the theme engine doesn't
/// understand — the exact regression `check_sections` itself was written to
/// close for the legacy handlers.
fn sections_shape(v: &serde_json::Value) -> Result<(), String> {
    let s = v.as_str().ok_or("expected a JSON-encoded string")?;
    let sections: Vec<sakka_content::content::space::Section> =
        serde_json::from_str(s).map_err(|e| format!("invalid sections JSON: {e}"))?;
    sakka_content::content::space::validate_sections(&sections)
}

/// The full settings manifest: every instance, space, and user setting the
/// scoped settings API knows about.
pub static MANIFEST: &[SettingDef] = &[
    // --- general ---
    SettingDef {
        key: "site.title",
        section: "general",
        legacy_field: Some("title"),
        ..BASE
    },
    SettingDef {
        key: "site.description",
        section: "general",
        legacy_field: Some("description"),
        ..BASE
    },
    SettingDef {
        key: "site.locale",
        section: "general",
        legacy_field: Some("locale"),
        ..BASE
    },
    SettingDef {
        key: "site.date_format",
        section: "general",
        legacy_field: Some("date_format"),
        ..BASE
    },
    // --- infra ---
    SettingDef {
        key: "base_url",
        section: "infra",
        flags: &[SettingFlag::RestartRequired],
        store: Store::Toml,
        legacy_field: Some("base_url"),
        ..BASE
    },
    SettingDef {
        key: "editor.tinymist_lsp",
        section: "infra",
        ty: SettingType::Bool,
        flags: &[SettingFlag::RestartRequired],
        store: Store::Toml,
        legacy_field: Some("editor_tinymist_lsp"),
        ..BASE
    },
    // --- registration ---
    SettingDef {
        key: "registration_open",
        section: "registration",
        ty: SettingType::Bool,
        flags: &[SettingFlag::AdminPrivate],
        legacy_field: Some("registration_open"),
        ..BASE
    },
    SettingDef {
        key: "default_role",
        section: "registration",
        ty: SettingType::Enum {
            allowed: &["admin", "editor", "author"],
        },
        flags: &[SettingFlag::AdminPrivate],
        legacy_field: Some("default_role"),
        ..BASE
    },
    SettingDef {
        key: "invite_ttl_hours",
        section: "registration",
        ty: SettingType::UInt { max: u64::MAX },
        flags: &[SettingFlag::AdminPrivate],
        legacy_field: Some("invite_ttl_hours"),
        ..BASE
    },
    // --- content ---
    SettingDef {
        key: "site.default_theme",
        section: "content",
        legacy_field: Some("default_theme"),
        ..BASE
    },
    SettingDef {
        key: "site.posts_per_page",
        section: "content",
        ty: SettingType::UInt { max: u64::MAX },
        legacy_field: Some("posts_per_page"),
        ..BASE
    },
    SettingDef {
        key: "site.default_license",
        section: "content",
        legacy_field: Some("default_license"),
        ..BASE
    },
    // "" = unset (falls back to the config default at read time) — matches the legacy wire contract, like logo_position/logo_size below.
    SettingDef {
        key: "site.default_visibility",
        section: "content",
        ty: SettingType::Enum {
            allowed: &["public", "unlisted", ""],
        },
        legacy_field: Some("default_visibility"),
        ..BASE
    },
    SettingDef {
        key: "site.show_license_footer",
        section: "content",
        ty: SettingType::Bool,
        legacy_field: Some("show_license_footer"),
        ..BASE
    },
    SettingDef {
        key: "site.show_license_badge",
        section: "content",
        ty: SettingType::Bool,
        legacy_field: Some("show_license_badge"),
        ..BASE
    },
    SettingDef {
        key: "site.homepage_theme",
        section: "content",
        legacy_field: Some("homepage_theme"),
        ..BASE
    },
    // --- branding ---
    SettingDef {
        key: "site.admin_bar_style",
        section: "branding",
        ty: SettingType::Enum {
            allowed: &["floating", "strip"],
        },
        legacy_field: Some("admin_bar_style"),
        ..BASE
    },
    SettingDef {
        key: "site.custom_snippets",
        section: "branding",
        ty: SettingType::Json,
        validate: Some(json_array),
        legacy_field: Some("custom_snippets"),
        ..BASE
    },
    SettingDef {
        key: "site.nav_links",
        section: "branding",
        ty: SettingType::Json,
        validate: Some(json_array),
        legacy_field: Some("nav_links"),
        ..BASE
    },
    SettingDef {
        key: "site.footer_text",
        section: "branding",
        legacy_field: Some("footer_text"),
        ..BASE
    },
    SettingDef {
        key: "header.logo_url",
        section: "branding",
        legacy_field: Some("logo_url"),
        ..BASE
    },
    SettingDef {
        key: "header.logo_position",
        section: "branding",
        ty: SettingType::Enum {
            allowed: &["left", "right", ""],
        },
        legacy_field: Some("logo_position"),
        ..BASE
    },
    SettingDef {
        key: "header.logo_size",
        section: "branding",
        ty: SettingType::Enum {
            allowed: &["small", "medium", "large", ""],
        },
        legacy_field: Some("logo_size"),
        ..BASE
    },
    SettingDef {
        key: "header.show_title",
        section: "branding",
        ty: SettingType::Bool,
        legacy_field: Some("show_title"),
        ..BASE
    },
    // --- crawler ---
    // Observation is instance-wide and independent of the enforcement preset.
    SettingDef {
        key: "crawler.observation_mode",
        section: "crawler",
        ty: SettingType::Enum {
            allowed: &["off", "observe"],
        },
        flags: &[SettingFlag::AdminPrivate],
        ..BASE
    },
    SettingDef {
        key: "crawler.observation_requests",
        section: "crawler",
        ty: SettingType::UInt { max: 100000 },
        flags: &[SettingFlag::AdminPrivate],
        validate: Some(positive_integer),
        ..BASE
    },
    SettingDef {
        key: "crawler.observation_documents",
        section: "crawler",
        ty: SettingType::UInt { max: 500 },
        flags: &[SettingFlag::AdminPrivate],
        validate: Some(positive_integer),
        ..BASE
    },
    SettingDef {
        key: "crawler.observation_mib",
        section: "crawler",
        ty: SettingType::UInt { max: 1024 },
        flags: &[SettingFlag::AdminPrivate],
        validate: Some(positive_integer),
        ..BASE
    },
    SettingDef {
        key: "crawler.observation_concurrent",
        section: "crawler",
        ty: SettingType::UInt { max: 128 },
        flags: &[SettingFlag::AdminPrivate],
        validate: Some(positive_integer),
        ..BASE
    },
    SettingDef {
        key: "crawler.policy",
        section: "crawler",
        ty: SettingType::Enum {
            allowed: &["open", "standard", "restrictive", "lockdown", "custom"],
        },
        legacy_field: Some("crawler_policy"),
        ..BASE
    },
    SettingDef {
        key: "crawler.seo_index",
        section: "crawler",
        ty: SettingType::Bool,
        legacy_field: Some("crawler_seo_index"),
        ..BASE
    },
    SettingDef {
        key: "crawler.ai_robots",
        section: "crawler",
        ty: SettingType::Bool,
        legacy_field: Some("crawler_ai_robots"),
        ..BASE
    },
    SettingDef {
        key: "crawler.ai_403",
        section: "crawler",
        ty: SettingType::Bool,
        legacy_field: Some("crawler_ai_403"),
        ..BASE
    },
    SettingDef {
        key: "crawler.ai_xrobots",
        section: "crawler",
        ty: SettingType::Bool,
        legacy_field: Some("crawler_ai_xrobots"),
        ..BASE
    },
    SettingDef {
        key: "crawler.honeypot",
        section: "crawler",
        ty: SettingType::Bool,
        legacy_field: Some("crawler_honeypot"),
        ..BASE
    },
    SettingDef {
        key: "crawler.tarpit",
        section: "crawler",
        ty: SettingType::Bool,
        legacy_field: Some("crawler_tarpit"),
        ..BASE
    },
    SettingDef {
        key: "crawler.canary_secret",
        section: "crawler",
        flags: &[SettingFlag::Secret, SettingFlag::Internal],
        ..BASE
    },
    // --- integrations (IP reputation, GeoIP) ---
    SettingDef {
        key: "security.ip_reputation_enabled",
        section: "integrations",
        ty: SettingType::Bool,
        legacy_field: Some("ip_reputation_enabled"),
        ..BASE
    },
    SettingDef {
        key: "security.ip_reputation_threshold",
        section: "integrations",
        ty: SettingType::UInt { max: 255 },
        legacy_field: Some("ip_reputation_threshold"),
        ..BASE
    },
    SettingDef {
        key: "security.abuseipdb_key",
        section: "integrations",
        flags: &[SettingFlag::Secret],
        legacy_field: Some("abuseipdb_key"),
        ..BASE
    },
    SettingDef {
        key: "security.crowdsec_url",
        section: "integrations",
        legacy_field: Some("crowdsec_url"),
        ..BASE
    },
    SettingDef {
        key: "security.crowdsec_key",
        section: "integrations",
        flags: &[SettingFlag::Secret],
        legacy_field: Some("crowdsec_key"),
        ..BASE
    },
    SettingDef {
        key: "security.block_tor",
        section: "integrations",
        ty: SettingType::Bool,
        legacy_field: Some("block_tor"),
        ..BASE
    },
    SettingDef {
        key: "security.block_vpn",
        section: "integrations",
        ty: SettingType::Bool,
        legacy_field: Some("block_vpn"),
        ..BASE
    },
    SettingDef {
        key: "security.getipintel_email",
        section: "integrations",
        flags: &[SettingFlag::Secret],
        legacy_field: Some("getipintel_email"),
        ..BASE
    },
    // Per-provider call allowances. Declared rather than discovered: the
    // shape differs per provider (AbuseIPDB bounds a day, GetIPIntel a
    // minute) and a daily allowance can't be learned safely — spend it
    // exploring in the morning and you're refused until midnight. `0`
    // means "use the provider's documented free tier".
    //
    // AdminPrivate: the numbers say which plan this instance is on, which
    // is operational detail an anonymous caller has no business reading.
    SettingDef {
        key: "security.abuseipdb_daily_quota",
        section: "integrations",
        ty: SettingType::UInt { max: 10_000_000 },
        flags: &[SettingFlag::AdminPrivate],
        ..BASE
    },
    SettingDef {
        key: "security.getipintel_minute_quota",
        section: "integrations",
        ty: SettingType::UInt { max: 100_000 },
        flags: &[SettingFlag::AdminPrivate],
        ..BASE
    },
    SettingDef {
        key: "geoip.mmdb_path",
        section: "integrations",
        legacy_field: Some("geoip_path"),
        ..BASE
    },
    SettingDef {
        key: "geoip.blocked_countries",
        section: "integrations",
        legacy_field: Some("geoip_blocked_countries"),
        ..BASE
    },
    SettingDef {
        key: "geoip.allowed_countries",
        section: "integrations",
        legacy_field: Some("geoip_allowed_countries"),
        ..BASE
    },
    // --- security ---
    // `security.mac_config` is a POLICY DOCUMENT (which network zones may
    // log in, whether MFA is required) — not a credential. An admin must be
    // able to read the current policy back, the same as `registration_open`/
    // `default_role` above. It used to be `Secret`-flagged, which meant
    // every read handler stripped it unconditionally: `SecuritySettings.vue`
    // always loaded `undefined` for it, silently rendered the page's
    // built-in default policy over whatever was actually stored, and a save
    // then clobbered the real stored policy with those defaults —
    // `AdminPrivate` fixes that fidelity loss while still hiding the
    // document from anonymous/non-admin callers (see `settings.rs`'s
    // `PRIVATE_RUNTIME_KEYS`). The WAN-MFA floor's enforcement side
    // (`enforce_admin_wan_mfa` in `engine/src/api/auth.rs`) is unaffected
    // either way — it reads straight off `sakka_db::mac::load_config`, never
    // through this API.
    //
    // The JSON shape check used to live only in the write-only secrets
    // endpoint (`put_instance_secret`, `settings_scoped.rs`) — the sole
    // write path while this key was `Secret`. It lives here now instead,
    // ported verbatim as the `mac_config` validate hook above:
    // `PATCH /settings/instance` is the only write path left for this key,
    // and a manifest `validate` hook is the one place every write to it runs
    // through.
    SettingDef {
        key: "security.mac_config",
        section: "security",
        ty: SettingType::Json,
        flags: &[SettingFlag::AdminPrivate],
        validate: Some(mac_config),
        legacy_field: Some("mac_config"),
        ..BASE
    },
    // --- media ---
    SettingDef {
        key: "media.convert.webp",
        section: "media",
        ty: SettingType::Bool,
        legacy_field: Some("media_convert_webp"),
        ..BASE
    },
    SettingDef {
        key: "media.convert.avif",
        section: "media",
        ty: SettingType::Bool,
        legacy_field: Some("media_convert_avif"),
        ..BASE
    },
    SettingDef {
        key: "media.convert.jxl",
        section: "media",
        ty: SettingType::Bool,
        legacy_field: Some("media_convert_jxl"),
        ..BASE
    },
    SettingDef {
        key: "media.convert.quality",
        section: "media",
        ty: SettingType::UInt { max: 255 },
        legacy_field: Some("media_convert_quality"),
        ..BASE
    },
    SettingDef {
        key: "media.convert.video_thumbnails",
        section: "media",
        ty: SettingType::Bool,
        legacy_field: Some("media_convert_video_thumbnails"),
        ..BASE
    },
    SettingDef {
        key: "media.convert.video.normalize",
        section: "media",
        ty: SettingType::Bool,
        legacy_field: Some("media_convert_video_normalize"),
        ..BASE
    },
    SettingDef {
        key: "media.convert.video.optimize",
        section: "media",
        ty: SettingType::Bool,
        legacy_field: Some("media_convert_video_optimize"),
        ..BASE
    },
    SettingDef {
        key: "media.convert.video.crf",
        section: "media",
        ty: SettingType::UInt { max: 255 },
        legacy_field: Some("media_convert_video_crf"),
        ..BASE
    },
    SettingDef {
        key: "media.convert.video.av1",
        section: "media",
        ty: SettingType::Bool,
        legacy_field: Some("media_convert_video_av1"),
        ..BASE
    },
    SettingDef {
        key: "media.convert.video.max_height",
        section: "media",
        ty: SettingType::UInt {
            max: u32::MAX as u64,
        },
        legacy_field: Some("media_convert_video_max_height"),
        ..BASE
    },
    // === space scope ===
    // All space settings live on typed `spaces` table columns and are
    // space-admin territory — no infra fields (`git_remote`, `backend_name`,
    // `space_type` stay system-admin-only via `PUT /spaces/{slug}`).
    // `legacy_field` mirrors the deleted `SpaceSettingsUpdate` struct's field
    // name, from before these fields moved into the manifest.
    SettingDef {
        key: "name",
        scope: SettingScope::Space,
        section: "space",
        store: Store::SpaceColumn,
        flags: &[SettingFlag::Required, SettingFlag::Presentation],
        legacy_field: Some("name"),
        ..BASE
    },
    SettingDef {
        key: "description",
        scope: SettingScope::Space,
        section: "space",
        store: Store::SpaceColumn,
        flags: &[SettingFlag::Presentation],
        legacy_field: Some("description"),
        ..BASE
    },
    SettingDef {
        key: "visibility",
        scope: SettingScope::Space,
        section: "space",
        store: Store::SpaceColumn,
        ty: SettingType::Enum {
            allowed: &["public", "unlisted", "private"],
        },
        flags: &[SettingFlag::Required],
        legacy_field: Some("visibility"),
        ..BASE
    },
    SettingDef {
        key: "theme",
        scope: SettingScope::Space,
        section: "space",
        store: Store::SpaceColumn,
        flags: &[SettingFlag::Presentation],
        legacy_field: Some("theme"),
        inherits_instance: Some("site.default_theme"),
        ..BASE
    },
    SettingDef {
        key: "default_visibility",
        scope: SettingScope::Space,
        section: "space",
        store: Store::SpaceColumn,
        ty: SettingType::Enum {
            allowed: &["public", "unlisted"],
        },
        legacy_field: Some("default_visibility"),
        inherits_instance: Some("site.default_visibility"),
        ..BASE
    },
    SettingDef {
        key: "default_license",
        scope: SettingScope::Space,
        section: "space",
        store: Store::SpaceColumn,
        legacy_field: Some("default_license"),
        inherits_instance: Some("site.default_license"),
        ..BASE
    },
    SettingDef {
        key: "layout",
        scope: SettingScope::Space,
        section: "space",
        store: Store::SpaceColumn,
        flags: &[SettingFlag::Presentation],
        legacy_field: Some("layout"),
        ..BASE
    },
    SettingDef {
        key: "sections",
        scope: SettingScope::Space,
        section: "space",
        store: Store::SpaceColumn,
        ty: SettingType::Json,
        flags: &[SettingFlag::Presentation],
        validate: Some(sections_shape),
        legacy_field: Some("sections"),
        ..BASE
    },
    SettingDef {
        key: "cover",
        scope: SettingScope::Space,
        section: "space",
        store: Store::SpaceColumn,
        flags: &[SettingFlag::Presentation],
        validate: Some(media_filename),
        legacy_field: Some("cover"),
        ..BASE
    },
    SettingDef {
        key: "cover_remix_id",
        scope: SettingScope::Space,
        section: "space",
        store: Store::SpaceColumn,
        ty: SettingType::Int,
        flags: &[SettingFlag::Presentation],
        legacy_field: Some("cover_remix_id"),
        ..BASE
    },
    SettingDef {
        key: "cover_video",
        scope: SettingScope::Space,
        section: "space",
        store: Store::SpaceColumn,
        flags: &[SettingFlag::Presentation],
        validate: Some(media_filename),
        legacy_field: Some("cover_video"),
        ..BASE
    },
    SettingDef {
        key: "card_label",
        scope: SettingScope::Space,
        section: "space",
        store: Store::SpaceColumn,
        flags: &[SettingFlag::Presentation],
        validate: Some(card_label),
        legacy_field: Some("card_label"),
        ..BASE
    },
    SettingDef {
        key: "accent_color",
        scope: SettingScope::Space,
        section: "space",
        store: Store::SpaceColumn,
        flags: &[SettingFlag::Presentation],
        validate: Some(accent_color),
        legacy_field: Some("accent_color"),
        ..BASE
    },
    SettingDef {
        key: "card_source",
        scope: SettingScope::Space,
        section: "space",
        store: Store::SpaceColumn,
        flags: &[SettingFlag::Presentation],
        validate: Some(card_source),
        legacy_field: Some("card_source"),
        ..BASE
    },
    SettingDef {
        key: "card_animation",
        scope: SettingScope::Space,
        section: "space",
        store: Store::SpaceColumn,
        flags: &[SettingFlag::Presentation],
        validate: Some(card_animation),
        legacy_field: Some("card_animation"),
        ..BASE
    },
    // === user scope ===
    // Per-user preferences, stored as a free-form key/value map (`UserPref`)
    // keyed by the exact kebab-case wire strings the editor's settings
    // dialog and appearance panel already read/write — see
    // `EditorSettingsDialog.vue`'s `PREF_KEYS` map and `storage-keys.ts`'s
    // `ADMIN_*`/`EDITOR_THEME_OVERRIDE` entries. Server-side type-tightening
    // of the enum-ish string prefs (e.g. `sidebar-side`, `admin-theme-mode`)
    // is deferred to the sub-project that rebuilds those controls; this
    // manifest's job for now is making key *existence* checkable.

    // --- editor-layout ---
    SettingDef {
        key: "sidebar-side",
        scope: SettingScope::User,
        section: "editor-layout",
        store: Store::UserPref,
        ..BASE
    },
    SettingDef {
        key: "sidebar-mode",
        scope: SettingScope::User,
        section: "editor-layout",
        store: Store::UserPref,
        ..BASE
    },
    SettingDef {
        key: "split-locked",
        scope: SettingScope::User,
        section: "editor-layout",
        ty: SettingType::Bool,
        store: Store::UserPref,
        ..BASE
    },
    // UI (`EditorSettingsDialog.vue`) clamps to 15–85; the bound here is the looser
    // percentage domain so legacy fractional values are never rejected.
    SettingDef {
        key: "split-ratio",
        scope: SettingScope::User,
        section: "editor-layout",
        ty: SettingType::Float {
            min: 0.0,
            max: 100.0,
        },
        store: Store::UserPref,
        ..BASE
    },
    SettingDef {
        key: "preview-layout",
        scope: SettingScope::User,
        section: "editor-layout",
        store: Store::UserPref,
        ..BASE
    },
    // --- editor ---
    SettingDef {
        key: "word-wrap",
        scope: SettingScope::User,
        section: "editor",
        ty: SettingType::Bool,
        store: Store::UserPref,
        ..BASE
    },
    SettingDef {
        key: "font-size",
        scope: SettingScope::User,
        section: "editor",
        ty: SettingType::UInt { max: 255 },
        store: Store::UserPref,
        ..BASE
    },
    SettingDef {
        key: "line-numbers",
        scope: SettingScope::User,
        section: "editor",
        ty: SettingType::Bool,
        store: Store::UserPref,
        ..BASE
    },
    SettingDef {
        key: "tab-size",
        scope: SettingScope::User,
        section: "editor",
        ty: SettingType::UInt { max: 255 },
        store: Store::UserPref,
        ..BASE
    },
    SettingDef {
        key: "show-whitespace",
        scope: SettingScope::User,
        section: "editor",
        ty: SettingType::Bool,
        store: Store::UserPref,
        ..BASE
    },
    SettingDef {
        key: "vim-mode",
        scope: SettingScope::User,
        section: "editor",
        ty: SettingType::Bool,
        store: Store::UserPref,
        ..BASE
    },
    SettingDef {
        key: "spell-check",
        scope: SettingScope::User,
        section: "editor",
        ty: SettingType::Bool,
        store: Store::UserPref,
        ..BASE
    },
    SettingDef {
        key: "autosave-interval",
        scope: SettingScope::User,
        section: "editor",
        ty: SettingType::UInt { max: u64::MAX },
        store: Store::UserPref,
        ..BASE
    },
    // --- accessibility ---
    SettingDef {
        key: "tab-moves-focus",
        scope: SettingScope::User,
        section: "accessibility",
        ty: SettingType::Bool,
        store: Store::UserPref,
        ..BASE
    },
    SettingDef {
        key: "admin-contrast",
        scope: SettingScope::User,
        section: "accessibility",
        store: Store::UserPref,
        ..BASE
    },
    SettingDef {
        key: "admin-focus-ring",
        scope: SettingScope::User,
        section: "accessibility",
        store: Store::UserPref,
        ..BASE
    },
    // Tri-state ('auto' | 'on' | 'off'), not a plain toggle — see useAdminTheme.ts's
    // `AdminReduceMotion` type. `ty` defaults to `Str` via `..BASE`.
    SettingDef {
        key: "admin-reduce-motion",
        scope: SettingScope::User,
        section: "accessibility",
        store: Store::UserPref,
        ..BASE
    },
    // --- appearance ---
    SettingDef {
        key: "admin-theme-seed",
        scope: SettingScope::User,
        section: "appearance",
        store: Store::UserPref,
        ..BASE
    },
    SettingDef {
        key: "admin-theme-mode",
        scope: SettingScope::User,
        section: "appearance",
        store: Store::UserPref,
        ..BASE
    },
    SettingDef {
        key: "admin-rail-style",
        scope: SettingScope::User,
        section: "appearance",
        store: Store::UserPref,
        ..BASE
    },
    SettingDef {
        key: "admin-font-display",
        scope: SettingScope::User,
        section: "appearance",
        store: Store::UserPref,
        ..BASE
    },
    SettingDef {
        key: "admin-bg-preset",
        scope: SettingScope::User,
        section: "appearance",
        store: Store::UserPref,
        ..BASE
    },
    SettingDef {
        key: "editor-theme-override",
        scope: SettingScope::User,
        section: "appearance",
        store: Store::UserPref,
        ..BASE
    },
    // ProfilePage's "Show 'New post' button on site" toggle (the public-page FAB).
    SettingDef {
        key: "editor_fab_visible",
        scope: SettingScope::User,
        section: "appearance",
        ty: SettingType::Bool,
        store: Store::UserPref,
        ..BASE
    },
];

/// Serializes [`MANIFEST`] to the metadata shape the frontend codegen chain
/// consumes: `schema_export::export::export_settings_manifest` writes this
/// to `engine/schema/settings_manifest.meta.json`, and
/// `web/scripts/gen-contracts.mjs` turns that into
/// `web/src/api/generated/settings-manifest.ts`. Mirrors every `SettingDef`
/// field except `validate` — a `fn` pointer can't be serialized, and its
/// rules are enforced server-side by [`validate_patch`] regardless of what
/// the client knows.
///
/// `Option` fields (`legacy_field`, `inherits_instance`, and `UInt`'s `max`
/// when it's the unbounded sentinel below) are omitted entirely rather than
/// emitted as `null`, so the generated TS type marks them optional
/// (`field?: T`) instead of nullable.
///
/// `UInt { max: u64::MAX }` is this manifest's spelling of "no upper bound"
/// (see [`SettingType::UInt`]). But every consumer of this JSON is a JS/TS
/// runtime that parses numbers as IEEE-754 doubles, which cannot represent
/// `u64::MAX` exactly (it loses precision above 2^53) — emitting it as a
/// number would silently round to a nearby-but-wrong value instead of
/// round-tripping. Omitting `max` for that sentinel sidesteps the lossy
/// encoding: an absent bound means unbounded. `u32::MAX` (used by
/// `media.convert.video.max_height`) fits an `f64` exactly and is emitted
/// normally.
#[cfg(test)]
pub fn manifest_meta_json() -> serde_json::Value {
    fn scope_str(s: SettingScope) -> &'static str {
        match s {
            SettingScope::Instance => "instance",
            SettingScope::Space => "space",
            SettingScope::User => "user",
        }
    }
    fn flag_str(f: SettingFlag) -> &'static str {
        match f {
            SettingFlag::Secret => "secret",
            SettingFlag::RestartRequired => "restart_required",
            SettingFlag::AdminPrivate => "admin_private",
            SettingFlag::Internal => "internal",
            SettingFlag::Required => "required",
            SettingFlag::Presentation => "presentation",
        }
    }
    fn type_json(ty: &SettingType) -> serde_json::Value {
        match *ty {
            SettingType::Bool => serde_json::json!({ "kind": "bool" }),
            SettingType::UInt { max } => {
                let mut obj = serde_json::Map::new();
                obj.insert("kind".into(), "uint".into());
                if max != u64::MAX {
                    obj.insert("max".into(), max.into());
                }
                serde_json::Value::Object(obj)
            }
            SettingType::Int => serde_json::json!({ "kind": "int" }),
            SettingType::Float { min, max } => {
                serde_json::json!({ "kind": "float", "min": min, "max": max })
            }
            SettingType::Str => serde_json::json!({ "kind": "str" }),
            SettingType::Enum { allowed } => {
                serde_json::json!({ "kind": "enum", "allowed": allowed })
            }
            SettingType::Json => serde_json::json!({ "kind": "json" }),
        }
    }

    let entries: Vec<serde_json::Value> = MANIFEST
        .iter()
        .map(|d| {
            let mut obj = serde_json::Map::new();
            obj.insert("key".into(), d.key.into());
            obj.insert("scope".into(), scope_str(d.scope).into());
            obj.insert("section".into(), d.section.into());
            obj.insert("type".into(), type_json(&d.ty));
            let flags: Vec<serde_json::Value> =
                d.flags.iter().map(|f| flag_str(*f).into()).collect();
            obj.insert("flags".into(), serde_json::Value::Array(flags));
            if let Some(legacy) = d.legacy_field {
                obj.insert("legacy_field".into(), legacy.into());
            }
            if let Some(inst) = d.inherits_instance {
                obj.insert("inherits_instance".into(), inst.into());
            }
            serde_json::Value::Object(obj)
        })
        .collect();
    serde_json::Value::Array(entries)
}

/// One key/value pair from an incoming PATCH request, resolved against the
/// manifest and coerced to its canonical string encoding — the same shape
/// every store (`Kv`, `SpaceColumn`, `UserPref`) persists. `value: None`
/// means "clear this space-level override back to its inherited instance
/// default" (see `SettingDef::inherits_instance`); it only ever occurs for
/// a `SettingScope::Space` key that isn't `SettingFlag::Required`.
#[derive(Debug)]
pub struct ValidatedEntry {
    pub def: &'static SettingDef,
    pub value: Option<String>,
}

/// Human-readable description of a `SettingType`'s accepted shape, used to
/// build the `"'{key}': expected {type}"` error. Bounds/allowed values are
/// baked into the description itself, since an out-of-range number or a
/// not-in-enum string is reported the same way as a shape mismatch — both
/// are just "not a valid value of this type".
fn describe_type(ty: &SettingType) -> String {
    match ty {
        SettingType::Bool => "bool".to_string(),
        SettingType::UInt { max } => format!("uint (0..={max})"),
        SettingType::Int => "int".to_string(),
        SettingType::Float { min, max } => format!("float ({min}..={max})"),
        SettingType::Str => "string".to_string(),
        SettingType::Enum { allowed } => format!("one of {allowed:?}"),
        SettingType::Json => "a JSON-encoded string".to_string(),
    }
}

/// Coerces a JSON value to `ty`'s canonical string encoding, applying
/// bounds/membership checks along the way. `None` covers every failure mode
/// (wrong JSON shape, out-of-range number, not-in-enum string) — the caller
/// turns that into a single `"expected {type}"` error, since `describe_type`
/// already spells out the bound/allowed values for whichever went wrong.
///
/// Bool/UInt/Int/Float accept both the native JSON shape and its string
/// encoding (`true`/`"true"`, `14`/`"14"`) — user-pref callers send
/// everything as strings today. Bool also accepts the legacy `"1"`/`"0"`
/// strings verbatim (see the Bool arm below for why). Str/Enum/Json only
/// ever accept a JSON string; a JSON object/array/number/bool is always a
/// type mismatch there.
fn coerce(ty: &SettingType, value: &serde_json::Value) -> Option<String> {
    match ty {
        SettingType::Bool => match value {
            serde_json::Value::Bool(b) => Some(if *b { "true" } else { "false" }.to_string()),
            serde_json::Value::String(s) if s == "true" => Some("true".to_string()),
            serde_json::Value::String(s) if s == "false" => Some("false".to_string()),
            // Legacy '1'/'0' vocabulary: `EditorSettingsDialog.vue`'s seven
            // editor toggles (split-locked, word-wrap, line-numbers,
            // show-whitespace, tab-moves-focus, vim-mode, spell-check) write
            // these exact strings and read them back with `=== '1'`, and
            // existing `user_preferences` rows already store '1'/'0' from
            // the legacy preferences endpoint, which accepted any string —
            // like `default_visibility`'s `""` above, previously-legal wire
            // vocabulary must stay legal. Preserved verbatim rather than
            // canonicalized to "true"/"false": `decode`'s Bool arm (in
            // `settings_scoped.rs`) passes any non-"true"/"false" string
            // through unchanged, so verbatim storage keeps the read-back
            // comparison working exactly as it did against the legacy
            // endpoint.
            serde_json::Value::String(s) if s == "1" || s == "0" => Some(s.clone()),
            _ => None,
        },
        SettingType::UInt { max } => {
            let n = match value {
                serde_json::Value::Number(n) => n.as_u64(),
                serde_json::Value::String(s) => s.parse::<u64>().ok(),
                _ => None,
            }?;
            (n <= *max).then(|| n.to_string())
        }
        SettingType::Int => {
            let n = match value {
                serde_json::Value::Number(n) => n.as_i64(),
                serde_json::Value::String(s) => s.parse::<i64>().ok(),
                _ => None,
            }?;
            Some(n.to_string())
        }
        SettingType::Float { min, max } => {
            let f = match value {
                serde_json::Value::Number(n) => n.as_f64(),
                serde_json::Value::String(s) => s.parse::<f64>().ok(),
                _ => None,
            }?;
            (!f.is_nan() && !f.is_infinite() && f >= *min && f <= *max).then(|| f.to_string())
        }
        SettingType::Str | SettingType::Json => value.as_str().map(String::from),
        SettingType::Enum { allowed } => {
            let s = value.as_str()?;
            allowed.contains(&s).then(|| s.to_string())
        }
    }
}

/// Validates an entire PATCH body against the manifest for `scope`,
/// resolving each key to a `ValidatedEntry` (a canonical string, or `None`
/// to clear a space override back to its inherited default).
///
/// Fails fast on the first invalid entry, rejecting the whole request
/// together — matching the legacy `update_settings` handler's all-or-nothing
/// behavior. This function is pure (no I/O, no db) so every future
/// instance/space/user endpoint can share it: resolve the patch, decide
/// what to persist, then let the caller perform the actual write.
pub fn validate_patch(
    scope: SettingScope,
    patch: &serde_json::Map<String, serde_json::Value>,
) -> Result<Vec<ValidatedEntry>, String> {
    let mut out = Vec::with_capacity(patch.len());
    for (key, value) in patch {
        let def = find(scope, key)
            .ok_or_else(|| format!("unknown setting '{key}' for scope {scope:?}"))?;
        if def.has(SettingFlag::Internal) {
            return Err(format!("'{key}' is not writable"));
        }
        if def.has(SettingFlag::Secret) {
            return Err(format!("'{key}' is a secret — use the secrets endpoint"));
        }
        if value.is_null() {
            if scope == SettingScope::Space && !def.has(SettingFlag::Required) {
                out.push(ValidatedEntry { def, value: None });
                continue;
            }
            return Err(format!("'{key}': null is not allowed"));
        }
        let canonical = coerce(&def.ty, value)
            .ok_or_else(|| format!("'{key}': expected {}", describe_type(&def.ty)))?;
        if let Some(validate_fn) = def.validate {
            validate_fn(value).map_err(|msg| format!("'{key}': {msg}"))?;
        }
        out.push(ValidatedEntry {
            def,
            value: Some(canonical),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests;

fn positive_integer(value: &serde_json::Value) -> Result<(), String> {
    if value.as_u64().is_some_and(|value| value > 0) {
        Ok(())
    } else {
        Err("must be greater than zero".into())
    }
}
