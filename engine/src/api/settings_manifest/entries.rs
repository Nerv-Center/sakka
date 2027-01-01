//! The settings manifest table: one `SettingDef` per instance, space and
//! user setting that the scoped settings API knows about.
//!
//! Data only. The types, the per-key `validate` hooks and the
//! `validate_patch` engine that reads this table live in the parent
//! module.

use crate::api::settings_manifest::{
    SettingDef, SettingFlag, SettingScope, SettingType, Store, accent_color, base_url,
    base_url_without_trailing_slash, card_animation, card_label, card_source, json_array,
    mac_config, media_filename, nav_links, positive_integer, sections_shape, space_name,
    zero_or_min_allowance,
};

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
    normalize: None,
};

/// The full settings manifest: every instance, space, and user setting the
/// scoped settings API knows about.
pub static MANIFEST: &[SettingDef] = &[
    // --- general ---
    SettingDef {
        key: "site.title",
        section: "general",
        flags: &[SettingFlag::RebuildRequired],
        legacy_field: Some("title"),
        ..BASE
    },
    SettingDef {
        key: "site.description",
        section: "general",
        flags: &[SettingFlag::RebuildRequired],
        legacy_field: Some("description"),
        ..BASE
    },
    // Public pages carry the locale as `<html lang>`, so saving it rebuilds them.
    SettingDef {
        key: "site.locale",
        section: "general",
        flags: &[SettingFlag::RebuildRequired],
        legacy_field: Some("locale"),
        ..BASE
    },
    // The admin UI reads the date format; the public pages do not show it,
    // so saving it needs no rebuild.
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
        flags: &[
            SettingFlag::RestartRequired,
            SettingFlag::RebuildRequired,
            SettingFlag::OperatorOnly,
        ],
        store: Store::Toml,
        validate: Some(base_url),
        normalize: Some(base_url_without_trailing_slash),
        legacy_field: Some("base_url"),
        ..BASE
    },
    // The LSP endpoint reads this from `sakka.toml` on every editor
    // connection, so a change applies without a restart.
    SettingDef {
        key: "editor.tinymist_lsp",
        flags: &[SettingFlag::OperatorOnly],
        section: "infra",
        ty: SettingType::Bool,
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
        key: "invite_ttl_hours",
        section: "registration",
        ty: SettingType::UInt {
            min: sakka_db::settings::INVITE_TTL_HOURS_MIN,
            max: sakka_db::settings::INVITE_TTL_HOURS_MAX,
        },
        flags: &[SettingFlag::AdminPrivate],
        legacy_field: Some("invite_ttl_hours"),
        ..BASE
    },
    // --- content ---
    SettingDef {
        key: "site.default_theme",
        section: "content",
        flags: &[SettingFlag::RebuildRequired],
        legacy_field: Some("default_theme"),
        ..BASE
    },
    SettingDef {
        key: "site.posts_per_page",
        section: "content",
        ty: SettingType::UInt {
            min: 0,
            max: u64::MAX,
        },
        flags: &[SettingFlag::RebuildRequired],
        legacy_field: Some("posts_per_page"),
        ..BASE
    },
    SettingDef {
        key: "site.default_license",
        section: "content",
        flags: &[SettingFlag::RebuildRequired],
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
        flags: &[SettingFlag::RebuildRequired],
        legacy_field: Some("show_license_footer"),
        ..BASE
    },
    SettingDef {
        key: "site.show_license_badge",
        section: "content",
        ty: SettingType::Bool,
        flags: &[SettingFlag::RebuildRequired],
        legacy_field: Some("show_license_badge"),
        ..BASE
    },
    SettingDef {
        key: "site.homepage_theme",
        section: "content",
        flags: &[SettingFlag::RebuildRequired],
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
        flags: &[SettingFlag::RebuildRequired],
        legacy_field: Some("admin_bar_style"),
        ..BASE
    },
    SettingDef {
        key: "site.custom_snippets",
        section: "branding",
        ty: SettingType::Json,
        flags: &[SettingFlag::RebuildRequired, SettingFlag::OperatorOnly],
        validate: Some(json_array),
        legacy_field: Some("custom_snippets"),
        ..BASE
    },
    SettingDef {
        key: "site.nav_links",
        section: "branding",
        ty: SettingType::Json,
        flags: &[SettingFlag::RebuildRequired],
        validate: Some(nav_links),
        legacy_field: Some("nav_links"),
        ..BASE
    },
    SettingDef {
        key: "site.footer_text",
        section: "branding",
        flags: &[SettingFlag::RebuildRequired],
        legacy_field: Some("footer_text"),
        ..BASE
    },
    SettingDef {
        key: "header.logo_url",
        section: "branding",
        flags: &[SettingFlag::RebuildRequired],
        legacy_field: Some("logo_url"),
        ..BASE
    },
    SettingDef {
        key: "header.logo_position",
        section: "branding",
        ty: SettingType::Enum {
            allowed: &["left", "right", ""],
        },
        flags: &[SettingFlag::RebuildRequired],
        legacy_field: Some("logo_position"),
        ..BASE
    },
    SettingDef {
        key: "header.logo_size",
        section: "branding",
        ty: SettingType::Enum {
            allowed: &["small", "medium", "large", ""],
        },
        flags: &[SettingFlag::RebuildRequired],
        legacy_field: Some("logo_size"),
        ..BASE
    },
    SettingDef {
        key: "header.show_title",
        section: "branding",
        ty: SettingType::Bool,
        flags: &[SettingFlag::RebuildRequired],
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
        ty: SettingType::UInt {
            min: 0,
            max: 100000,
        },
        flags: &[SettingFlag::AdminPrivate],
        validate: Some(positive_integer),
        ..BASE
    },
    SettingDef {
        key: "crawler.observation_documents",
        section: "crawler",
        ty: SettingType::UInt { min: 0, max: 500 },
        flags: &[SettingFlag::AdminPrivate],
        validate: Some(positive_integer),
        ..BASE
    },
    SettingDef {
        key: "crawler.observation_mib",
        section: "crawler",
        ty: SettingType::UInt { min: 0, max: 1024 },
        flags: &[SettingFlag::AdminPrivate],
        validate: Some(positive_integer),
        ..BASE
    },
    SettingDef {
        key: "crawler.observation_concurrent",
        section: "crawler",
        ty: SettingType::UInt { min: 0, max: 128 },
        flags: &[SettingFlag::AdminPrivate],
        validate: Some(positive_integer),
        ..BASE
    },
    // The build adds canary tokens to every page when the policy's AI or
    // honeypot rules are on (`crawlers::canary_active`), so those rules
    // need a rebuild. `seo_index` and `tarpit` act per request only.
    SettingDef {
        key: "crawler.policy",
        section: "crawler",
        ty: SettingType::Enum {
            allowed: &["open", "standard", "restrictive", "lockdown", "custom"],
        },
        flags: &[SettingFlag::RebuildRequired],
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
        flags: &[SettingFlag::RebuildRequired],
        legacy_field: Some("crawler_ai_robots"),
        ..BASE
    },
    SettingDef {
        key: "crawler.ai_403",
        section: "crawler",
        ty: SettingType::Bool,
        flags: &[SettingFlag::RebuildRequired],
        legacy_field: Some("crawler_ai_403"),
        ..BASE
    },
    SettingDef {
        key: "crawler.ai_xrobots",
        section: "crawler",
        ty: SettingType::Bool,
        flags: &[SettingFlag::RebuildRequired],
        legacy_field: Some("crawler_ai_xrobots"),
        ..BASE
    },
    SettingDef {
        key: "crawler.honeypot",
        section: "crawler",
        ty: SettingType::Bool,
        flags: &[SettingFlag::RebuildRequired],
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
        ty: SettingType::UInt { min: 0, max: 255 },
        legacy_field: Some("ip_reputation_threshold"),
        ..BASE
    },
    SettingDef {
        key: "security.abuseipdb_key",
        section: "integrations",
        flags: &[SettingFlag::Secret, SettingFlag::OperatorOnly],
        legacy_field: Some("abuseipdb_key"),
        ..BASE
    },
    SettingDef {
        key: "security.crowdsec_url",
        flags: &[SettingFlag::OperatorOnly],
        section: "integrations",
        legacy_field: Some("crowdsec_url"),
        ..BASE
    },
    SettingDef {
        key: "security.crowdsec_key",
        section: "integrations",
        flags: &[SettingFlag::Secret, SettingFlag::OperatorOnly],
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
        flags: &[SettingFlag::Secret, SettingFlag::OperatorOnly],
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
        ty: SettingType::UInt {
            min: 0,
            max: 10_000_000,
        },
        flags: &[SettingFlag::AdminPrivate],
        ..BASE
    },
    SettingDef {
        key: "security.getipintel_minute_quota",
        section: "integrations",
        ty: SettingType::UInt {
            min: 0,
            max: 100_000,
        },
        flags: &[SettingFlag::AdminPrivate],
        ..BASE
    },
    SettingDef {
        key: "geoip.mmdb_path",
        flags: &[SettingFlag::OperatorOnly],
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
    // `invite_ttl_hours` above. It used to be `Secret`-flagged, which meant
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
        flags: &[SettingFlag::AdminPrivate, SettingFlag::OperatorOnly],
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
        ty: SettingType::UInt { min: 0, max: 255 },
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
        ty: SettingType::UInt { min: 0, max: 255 },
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
            min: 0,
            max: u32::MAX as u64,
        },
        legacy_field: Some("media_convert_video_max_height"),
        ..BASE
    },
    SettingDef {
        key: "media.upload.site_cap_bytes",
        section: "media",
        ty: SettingType::UInt {
            min: 0,
            max: u64::MAX,
        },
        legacy_field: None,
        ..BASE
    },
    SettingDef {
        key: "media.upload.free_space_floor_bytes",
        section: "media",
        ty: SettingType::UInt {
            min: 0,
            max: u64::MAX,
        },
        legacy_field: None,
        ..BASE
    },
    SettingDef {
        key: "media.upload.default_allowance_bytes",
        section: "media",
        ty: SettingType::UInt {
            min: 0,
            max: u64::MAX,
        },
        legacy_field: None,
        validate: Some(zero_or_min_allowance),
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
        validate: Some(space_name),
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
    // is not done yet; this manifest's job for now is making key *existence*
    // checkable.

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
        ty: SettingType::UInt { min: 0, max: 255 },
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
        ty: SettingType::UInt { min: 0, max: 255 },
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
        ty: SettingType::UInt {
            min: 0,
            max: u64::MAX,
        },
        store: Store::UserPref,
        ..BASE
    },
    SettingDef {
        key: "paste-mode",
        scope: SettingScope::User,
        section: "editor",
        ty: SettingType::Enum {
            allowed: &["formatted", "plain"],
        },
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
