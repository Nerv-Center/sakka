pub mod build;

use std::collections::HashMap;

use super::Pool;

pub mod admin_write;
use anyhow::{Context, Result};
pub use sakka_content::config::SiteOverrides;

pub const REGISTRATION_OPEN: &str = "registration_open";
pub const INVITE_TTL_HOURS: &str = "invite_ttl_hours";
/// Invite links stay valid for one hour to one year.
pub const INVITE_TTL_HOURS_MIN: u64 = 1;
pub const INVITE_TTL_HOURS_MAX: u64 = 8760;

// Invite-policy cascade keys (global defaults). Per-space overrides use the
// namespaced key built by `space_invite_key(slug, leaf)`. Resolution order is
// per-space override -> global default -> hardcoded fallback. The override key
// is set ONLY by an instance admin; a space-admin cannot raise their own ceiling.
pub const INVITE_ROLE_CEILING: &str = "invite.role_ceiling"; // default "editor"
pub const INVITE_MAX_USES_CAP: &str = "invite.max_uses_cap"; // default 25
pub const INVITE_TTL_CAP_HOURS: &str = "invite.ttl_cap_hours"; // default 720 (30d)

// Mutable site settings (DB-primary, seeded from sakka.toml on first boot)
pub const SITE_TITLE: &str = "site.title";
pub const SITE_DESCRIPTION: &str = "site.description";
pub const SITE_DEFAULT_THEME: &str = "site.default_theme";
pub const SITE_LOCALE: &str = "site.locale";
pub const SITE_DATE_FORMAT: &str = "site.date_format";
pub const SITE_POSTS_PER_PAGE: &str = "site.posts_per_page";
pub const SITE_DEFAULT_LICENSE: &str = "site.default_license";
pub const SITE_DEFAULT_VISIBILITY: &str = "site.default_visibility";

// Component config keys
pub const SP_BLUR_AMOUNT: &str = "component.spoiler.blur_amount";
pub const SP_PLACEHOLDER_BG: &str = "component.spoiler.placeholder_bg";
pub const SP_PLACEHOLDER_FG: &str = "component.spoiler.placeholder_fg";
pub const SP_REVEAL_LABEL: &str = "component.spoiler.reveal_label";
pub const SP_REVEAL_PRESET: &str = "component.spoiler.reveal_preset";
pub const SP_REVEAL_ICON: &str = "component.spoiler.reveal_icon";
pub const SP_REVEAL_TRANSLATIONS: &str = "component.spoiler.reveal_translations";
pub const SP_PLACEHOLDER_PATTERN: &str = "component.spoiler.placeholder_pattern";
pub const SP_PLACEHOLDER_IMAGE: &str = "component.spoiler.placeholder_image";

// Carousel component config keys
pub const CR_TRANSITION_SPEED: &str = "component.carousel.transition_speed";
pub const CR_SHOW_ARROWS: &str = "component.carousel.show_arrows";
pub const CR_SHOW_DOTS: &str = "component.carousel.show_dots";
pub const CR_MAX_HEIGHT: &str = "component.carousel.max_height";
pub const CR_OBJECT_FIT: &str = "component.carousel.object_fit";

// Compare slider component config keys
pub const CM_HANDLE_COLOR: &str = "component.compare.handle_color";
pub const CM_HANDLE_WIDTH: &str = "component.compare.handle_width";
pub const CM_SHOW_LABELS: &str = "component.compare.show_labels";

// Cards component config keys
pub const CD_SHAPE: &str = "component.cards.shape";
pub const CD_DEPTH: &str = "component.cards.depth";
pub const CD_BORDERS: &str = "component.cards.borders";

// Layout config keys — site-wide
pub const LAYOUT_MAX_WIDTH: &str = "layout.max_width";
pub const LAYOUT_STICKY_NAV: &str = "layout.sticky_nav";
pub const LAYOUT_GRID_MIN_WIDTH: &str = "layout.grid_min_width";

pub const LAYOUT_GRID_MAX_COLUMNS: &str = "layout.grid_max_columns";
pub const LAYOUT_POST_FOLLOWS_PAGE: &str = "layout.post_follows_page";

// Layout config keys — posts
pub const LAYOUT_POST_WIDTH: &str = "layout.post_width";
pub const LAYOUT_TOC: &str = "layout.toc";
pub const LAYOUT_SHOW_TAGS: &str = "layout.show_tags";
pub const LAYOUT_SHOW_DATE: &str = "layout.show_date";
pub const LAYOUT_SHOW_AUTHOR: &str = "layout.show_author";

// Home page + footer
pub const HOME_SECTIONS: &str = "home.sections";
pub const SITE_FOOTER_TEXT: &str = "site.footer_text";

// Custom navigation links (JSON array of {label, url, icon?})
pub const NAV_LINKS: &str = "site.nav_links";

// Admin bar
pub const ADMIN_BAR_STYLE: &str = "site.admin_bar_style";

// Homepage theme (independent of default_theme)
pub const HOMEPAGE_THEME: &str = "site.homepage_theme";

// IP reputation
pub const IP_REPUTATION_ENABLED: &str = "security.ip_reputation_enabled";
pub const IP_REPUTATION_THRESHOLD: &str = "security.ip_reputation_threshold";
pub const IP_REPUTATION_ABUSEIPDB_KEY: &str = "security.abuseipdb_key";
pub const IP_REPUTATION_CROWDSEC_URL: &str = "security.crowdsec_url";
pub const IP_REPUTATION_CROWDSEC_KEY: &str = "security.crowdsec_key";
pub const IP_REPUTATION_BLOCK_TOR: &str = "security.block_tor";
pub const IP_REPUTATION_BLOCK_VPN: &str = "security.block_vpn";
pub const IP_REPUTATION_GETIPINTEL_EMAIL: &str = "security.getipintel_email";
/// Calls/day this instance may make to AbuseIPDB. Empty or 0 = the free
/// tier's documented allowance. Raise it to match a paid plan.
pub const IP_REPUTATION_ABUSEIPDB_DAILY_QUOTA: &str = "security.abuseipdb_daily_quota";
/// Calls/minute this instance may make to GetIPIntel. Empty or 0 = the
/// free tier's documented allowance.
pub const IP_REPUTATION_GETIPINTEL_MINUTE_QUOTA: &str = "security.getipintel_minute_quota";
pub const MAC_CONFIG: &str = "security.mac_config";

// License display
pub const SHOW_LICENSE_FOOTER: &str = "site.show_license_footer";
pub const SHOW_LICENSE_BADGE: &str = "site.show_license_badge";

// Contacts page (linktree-style contact/social page)
pub const CONTACTS_LINKS: &str = "contacts.links";
pub const CONTACTS_PATH: &str = "contacts.path";
pub const CONTACTS_TITLE: &str = "contacts.title";
pub const CONTACTS_BIO: &str = "contacts.bio";
pub const CONTACTS_IN_NAV: &str = "contacts.in_nav";

// Custom CSS (appended to theme style.css on build) — legacy, migrated to snippets
pub const SITE_CUSTOM_CSS: &str = "site.custom_css";

// Custom JS (injected into pages on build, gated by security.allow_custom_js) — legacy
pub const SITE_CUSTOM_JS: &str = "site.custom_js";

// Custom code snippets (JSON array of {id, name, type, code, enabled, sort_order})
pub const SITE_CUSTOM_SNIPPETS: &str = "site.custom_snippets";

// Header branding (logo, title visibility)
pub const HEADER_LOGO_URL: &str = "header.logo_url";
pub const HEADER_LOGO_POSITION: &str = "header.logo_position";
pub const HEADER_LOGO_SIZE: &str = "header.logo_size";
pub const HEADER_SHOW_TITLE: &str = "header.show_title";

// Crawler / bot policy
pub const CRAWLER_POLICY: &str = "crawler.policy";
pub const CANARY_SECRET: &str = "crawler.canary_secret";

// Custom crawler flags (only used when policy = "custom")
pub const CRAWLER_SEO_INDEX: &str = "crawler.seo_index";
pub const CRAWLER_AI_ROBOTS: &str = "crawler.ai_robots";
pub const CRAWLER_AI_403: &str = "crawler.ai_403";
pub const CRAWLER_AI_XROBOTS: &str = "crawler.ai_xrobots";
pub const CRAWLER_HONEYPOT: &str = "crawler.honeypot";
pub const CRAWLER_TARPIT: &str = "crawler.tarpit";

// Media conversion settings
pub const MEDIA_CONVERT_WEBP: &str = "media.convert.webp";
pub const MEDIA_CONVERT_AVIF: &str = "media.convert.avif";
pub const MEDIA_CONVERT_JXL: &str = "media.convert.jxl";
pub const MEDIA_CONVERT_QUALITY: &str = "media.convert.quality";
pub const MEDIA_CONVERT_VIDEO_THUMBNAILS: &str = "media.convert.video_thumbnails";

// Video transcoding settings (read by the baitai worker via params_json snapshot)
pub const MEDIA_CONVERT_VIDEO_NORMALIZE: &str = "media.convert.video.normalize";
pub const MEDIA_CONVERT_VIDEO_OPTIMIZE: &str = "media.convert.video.optimize";
pub const MEDIA_CONVERT_VIDEO_CRF: &str = "media.convert.video.crf";
pub const MEDIA_CONVERT_VIDEO_AV1: &str = "media.convert.video.av1";
pub const MEDIA_CONVERT_VIDEO_MAX_HEIGHT: &str = "media.convert.video.max_height";

// Upload limits
pub const MEDIA_UPLOAD_SITE_CAP_BYTES: &str = "media.upload.site_cap_bytes";
pub const MEDIA_UPLOAD_FREE_SPACE_FLOOR_BYTES: &str = "media.upload.free_space_floor_bytes";
pub const MEDIA_UPLOAD_DEFAULT_ALLOWANCE_BYTES: &str = "media.upload.default_allowance_bytes";

/// The `site.default_theme` and `site.homepage_theme` settings, empty values
/// as `None`, read in one query.
pub async fn get_theme_settings(pool: &Pool) -> Result<(Option<String>, Option<String>)> {
    let rows: Vec<(String, String)> = sqlx::query_as(crate::sq(
        "SELECT key, value FROM settings WHERE key IN ($1, $2)",
    ))
    .bind(SITE_DEFAULT_THEME)
    .bind(HOMEPAGE_THEME)
    .fetch_all(pool)
    .await?;
    let value = |key: &str| {
        rows.iter()
            .find(|(k, v)| k == key && !v.is_empty())
            .map(|(_, v)| v.clone())
    };
    Ok((value(SITE_DEFAULT_THEME), value(HOMEPAGE_THEME)))
}

/// Load current mutable site settings from the DB.
pub async fn get_site_overrides(pool: &Pool) -> Result<SiteOverrides> {
    let non_empty = |v: Option<String>| v.filter(|s| !s.is_empty());
    Ok(SiteOverrides {
        title: non_empty(get(pool, SITE_TITLE).await?),
        description: non_empty(get(pool, SITE_DESCRIPTION).await?),
        default_theme: non_empty(get(pool, SITE_DEFAULT_THEME).await?),
        locale: non_empty(get(pool, SITE_LOCALE).await?),
        date_format: non_empty(get(pool, SITE_DATE_FORMAT).await?),
        posts_per_page: get(pool, SITE_POSTS_PER_PAGE)
            .await?
            .as_deref()
            .and_then(|v| v.parse().ok()),
        default_license: non_empty(get(pool, SITE_DEFAULT_LICENSE).await?),
        default_visibility: non_empty(get(pool, SITE_DEFAULT_VISIBILITY).await?),
        footer_text: non_empty(get(pool, SITE_FOOTER_TEXT).await?),
        admin_bar_style: non_empty(get(pool, ADMIN_BAR_STYLE).await?),
        homepage_theme: non_empty(get(pool, HOMEPAGE_THEME).await?),
        show_license_footer: get(pool, SHOW_LICENSE_FOOTER).await?.map(|v| v != "false"),
        show_license_badge: get(pool, SHOW_LICENSE_BADGE).await?.map(|v| v != "false"),
        nav_links: None, // Nav links are read separately in build_async
        logo_url: non_empty(get(pool, HEADER_LOGO_URL).await?),
        logo_position: non_empty(get(pool, HEADER_LOGO_POSITION).await?),
        logo_size: non_empty(get(pool, HEADER_LOGO_SIZE).await?),
        show_title: get(pool, HEADER_SHOW_TITLE).await?.map(|v| v != "false"),
    })
}

/// Seed mutable site settings from TOML config on first startup.
///
/// Only updates rows where `updated_at = 0` (migration placeholder sentinel).
/// Subsequent startups are no-ops because user edits set a real timestamp.
pub async fn seed_site_settings(
    pool: &Pool,
    title: &str,
    description: Option<&str>,
    default_theme: Option<&str>,
    locale: Option<&str>,
    date_format: Option<&str>,
    posts_per_page: Option<usize>,
) -> Result<()> {
    let now = sakka_content::dates::now_seconds();
    let ppp = posts_per_page.map(|n| n.to_string()).unwrap_or_default();
    let str_entries: &[(&str, &str)] = &[
        (SITE_TITLE, title),
        (SITE_DESCRIPTION, description.unwrap_or("")),
        (SITE_DEFAULT_THEME, default_theme.unwrap_or("")),
        (SITE_LOCALE, locale.unwrap_or("")),
        (SITE_DATE_FORMAT, date_format.unwrap_or("")),
        (SITE_POSTS_PER_PAGE, &ppp),
    ];
    for (key, val) in str_entries {
        sqlx::query(crate::sq(
            "UPDATE settings SET value = $1, updated_at = $2 WHERE key = $3 AND updated_at = 0",
        ))
        .bind(*val)
        .bind(now)
        .bind(*key)
        .execute(pool)
        .await?;
    }
    Ok(())
}

pub async fn get(pool: &Pool, key: &str) -> Result<Option<String>> {
    let row: Option<(String,)> =
        sqlx::query_as(crate::sq("SELECT value FROM settings WHERE key = $1"))
            .bind(key)
            .fetch_optional(pool)
            .await?;
    Ok(row.map(|(v,)| v))
}

pub async fn set(pool: &Pool, key: &str, value: &str) -> Result<()> {
    let now = sakka_content::dates::now_seconds();
    sqlx::query(crate::sq(
        "INSERT INTO settings (key, value, updated_at) VALUES ($1, $2, $3)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
    ))
    .bind(key)
    .bind(value)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn delete(pool: &Pool, key: &str) -> Result<()> {
    sqlx::query(crate::sq("DELETE FROM settings WHERE key = $1"))
        .bind(key)
        .execute(pool)
        .await?;
    Ok(())
}

/// Upsert multiple settings in a single transaction.
pub async fn set_batch(pool: &Pool, entries: &[(&str, &str)]) -> Result<usize> {
    let now = sakka_content::dates::now_seconds();
    let mut tx = pool.begin().await?;
    let mut count = 0usize;
    for (key, value) in entries {
        sqlx::query(
            crate::sq("INSERT INTO settings (key, value, updated_at) VALUES ($1, $2, $3)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at"),
        )
        .bind(*key)
        .bind(*value)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        count += 1;
    }
    tx.commit().await?;
    Ok(count)
}

pub async fn get_all(pool: &Pool) -> Result<HashMap<String, String>> {
    let rows: Vec<(String, String)> = sqlx::query_as(crate::sq(
        "SELECT key, value FROM settings ORDER BY key ASC",
    ))
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().collect())
}

// --- Typed helpers ---

pub async fn registration_open(pool: &Pool) -> Result<bool> {
    let val = get(pool, REGISTRATION_OPEN)
        .await?
        .unwrap_or_else(|| "false".to_string());
    Ok(val.trim() == "true")
}

pub async fn invite_ttl_hours(pool: &Pool) -> Result<u64> {
    let val = get(pool, INVITE_TTL_HOURS)
        .await?
        .unwrap_or_else(|| "72".to_string());
    val.trim()
        .parse::<u64>()
        .with_context(|| format!("invalid invite_ttl_hours value: {val:?}"))
}

/// Build the per-space override key for an invite-policy leaf, e.g.
/// `space.tech.role_ceiling`. The instance admin writes this to override the
/// global default for one space.
pub fn space_invite_key(space_slug: &str, leaf: &str) -> String {
    format!("space.{space_slug}.{leaf}")
}

/// Build the per-space customization policy key.
pub fn space_customization_key(space_slug: &str) -> String {
    format!("space.{space_slug}.allow_space_admins")
}

/// Whether a space-admin may change this space's presentation settings.
///
/// A missing key preserves the historical behavior and allows customization.
/// A malformed stored value fails closed rather than accidentally restoring
/// authority through a corrupt or manually-edited setting.
pub async fn space_admin_customization_allowed(pool: &Pool, space_slug: &str) -> bool {
    match get(pool, &space_customization_key(space_slug)).await {
        Ok(None) => true,
        Ok(Some(value)) => value.trim().parse::<bool>().unwrap_or(false),
        Err(_) => false,
    }
}

/// Read a cascade value: per-space override -> global default -> `fallback`.
async fn cascade_get(
    pool: &Pool,
    space_slug: &str,
    space_leaf: &str,
    global_key: &str,
    fallback: &str,
) -> String {
    if let Ok(Some(v)) = get(pool, &space_invite_key(space_slug, space_leaf)).await {
        return v;
    }
    if let Ok(Some(v)) = get(pool, global_key).await {
        return v;
    }
    fallback.to_string()
}

/// The per-space invite role ceiling: the highest per-space role a space-admin
/// may grant via an invitation. Cascade: per-space override -> global -> "editor".
pub async fn invite_role_ceiling(pool: &Pool, space_slug: &str) -> String {
    cascade_get(
        pool,
        space_slug,
        "role_ceiling",
        INVITE_ROLE_CEILING,
        "editor",
    )
    .await
}

/// The per-space `max_uses` cap. Cascade: per-space override -> global -> 25.
///
/// Always returns at least 1. A stored value of `"0"` or a negative number is
/// floored to 1 so that `clamp(1, cap)` in the invitation handler can never
/// panic with "min > max".
pub async fn invite_max_uses_cap(pool: &Pool, space_slug: &str) -> i64 {
    cascade_get(pool, space_slug, "max_uses_cap", INVITE_MAX_USES_CAP, "25")
        .await
        .trim()
        .parse()
        .unwrap_or(25)
        .max(1)
}

/// The per-space invite TTL cap in hours. Cascade: per-space override -> global -> 720.
pub async fn invite_ttl_cap_hours(pool: &Pool, space_slug: &str) -> i64 {
    cascade_get(
        pool,
        space_slug,
        "ttl_cap_hours",
        INVITE_TTL_CAP_HOURS,
        "720",
    )
    .await
    .trim()
    .parse()
    .unwrap_or(720)
}

/// Per-space role rank for ceiling comparison. reader < author < editor < space-admin.
/// Returns None for anything that is not a per-space role (system roles, typos).
fn invite_role_rank(role: &str) -> Option<u8> {
    match role {
        "reader" => Some(0),
        "author" => Some(1),
        "editor" => Some(2),
        "space-admin" => Some(3),
        _ => None,
    }
}

/// True iff `role` is a valid per-space role at or below `ceiling`. Any system
/// role (admin/user) or unknown string returns false on either side.
pub fn role_at_or_below(role: &str, ceiling: &str) -> bool {
    match (invite_role_rank(role), invite_role_rank(ceiling)) {
        (Some(r), Some(c)) => r <= c,
        _ => false,
    }
}

/// Raw instance-level layout overrides. A field is `Some` only when the
/// operator explicitly saved that value (reset deletes the row); `None` means
/// "inherit from the theme". Fallbacks live in the engine's layout cascade,
/// not here.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LayoutOverrides {
    pub max_width: Option<i64>,
    pub sticky_nav: Option<bool>,
    pub grid_min_width: Option<i64>,
    pub grid_max_columns: Option<i64>,
    pub post_width: Option<i64>,
    pub post_follows_page: Option<bool>,
    pub toc: Option<String>,
    pub show_tags: Option<bool>,
    pub show_date: Option<bool>,
    pub show_author: Option<bool>,
}

pub async fn layout_overrides(pool: &Pool) -> LayoutOverrides {
    build::layout_overrides(pool).await.unwrap_or_default()
}

pub async fn home_sections(pool: &Pool) -> String {
    build::home_sections(pool)
        .await
        .unwrap_or_else(|_| build::DEFAULT_HOME_SECTIONS.into())
}

pub async fn crawler_policy(pool: &Pool) -> String {
    build::crawler_policy(pool)
        .await
        .unwrap_or_else(|_| "standard".into())
}

/// Load all `crawler.*` settings needed for custom flag resolution.
/// Returns a map of key→value for the crawler namespace.
pub async fn crawler_custom_flags(pool: &Pool) -> HashMap<String, String> {
    build::crawler_custom_flags(pool).await.unwrap_or_default()
}

/// Get or auto-generate the canary secret (site-specific key for watermarking).
/// Generated once on first access, then persisted in the settings table.
pub async fn canary_secret(pool: &Pool) -> String {
    build::canary_secret(pool)
        .await
        .unwrap_or_else(|_| build::new_canary_secret())
}

/// The canary secret if one was generated, without creating it. A read that
/// only checks a canary must not write the secret.
pub async fn canary_secret_if_present(pool: &Pool) -> Result<Option<String>> {
    Ok(get(pool, CANARY_SECRET)
        .await?
        .filter(|secret| !secret.is_empty()))
}

pub async fn custom_snippets(pool: &Pool) -> String {
    get(pool, SITE_CUSTOM_SNIPPETS)
        .await
        .ok()
        .flatten()
        .unwrap_or_else(|| "[]".to_string())
}

/// Load snippets, migrating legacy `site.custom_css` / `site.custom_js` on first call.
/// If `site.custom_snippets` is already populated, returns it as-is.
/// Otherwise, creates snippets from legacy values and clears the legacy keys.
pub async fn custom_snippets_migrated(pool: &Pool) -> String {
    build::custom_snippets_migrated(pool)
        .await
        .unwrap_or_else(|_| "[]".into())
}

pub async fn custom_js(pool: &Pool) -> String {
    get(pool, SITE_CUSTOM_JS)
        .await
        .ok()
        .flatten()
        .unwrap_or_default()
}

pub async fn custom_css(pool: &Pool) -> String {
    get(pool, SITE_CUSTOM_CSS)
        .await
        .ok()
        .flatten()
        .unwrap_or_default()
}

pub async fn footer_text(pool: &Pool) -> String {
    get(pool, SITE_FOOTER_TEXT)
        .await
        .ok()
        .flatten()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod invite_policy_tests {
    use super::*;
    use crate::test_support::pool as test_database;

    #[tokio::test]
    async fn role_ceiling_defaults_to_editor() {
        let pool = test_database().await;
        assert_eq!(invite_role_ceiling(&pool, "tech").await, "editor");
    }

    #[tokio::test]
    async fn customization_policy_defaults_true_is_space_scoped_and_fails_closed() {
        let pool = test_database().await;

        assert!(space_admin_customization_allowed(&pool, "tech").await);

        set(&pool, &space_customization_key("tech"), "false")
            .await
            .unwrap();
        assert!(!space_admin_customization_allowed(&pool, "tech").await);
        assert!(space_admin_customization_allowed(&pool, "cooking").await);

        set(&pool, &space_customization_key("tech"), "true")
            .await
            .unwrap();
        assert!(space_admin_customization_allowed(&pool, "tech").await);

        set(&pool, &space_customization_key("tech"), "not-a-boolean")
            .await
            .unwrap();
        assert!(
            !space_admin_customization_allowed(&pool, "tech").await,
            "malformed persisted policy must fail closed"
        );
    }

    #[tokio::test]
    async fn role_ceiling_global_then_space_override() {
        let pool = test_database().await;
        // Global default raised to author.
        set(&pool, INVITE_ROLE_CEILING, "author").await.unwrap();
        assert_eq!(invite_role_ceiling(&pool, "tech").await, "author");
        // Per-space override on tech raises it to space-admin; cooking still inherits.
        set(
            &pool,
            &space_invite_key("tech", "role_ceiling"),
            "space-admin",
        )
        .await
        .unwrap();
        assert_eq!(invite_role_ceiling(&pool, "tech").await, "space-admin");
        assert_eq!(invite_role_ceiling(&pool, "cooking").await, "author");
    }

    #[tokio::test]
    async fn caps_default_and_override() {
        let pool = test_database().await;
        // Defaults.
        assert_eq!(invite_max_uses_cap(&pool, "tech").await, 25);
        assert_eq!(invite_ttl_cap_hours(&pool, "tech").await, 720);
        // Global cap override.
        set(&pool, INVITE_MAX_USES_CAP, "5").await.unwrap();
        set(&pool, INVITE_TTL_CAP_HOURS, "168").await.unwrap();
        assert_eq!(invite_max_uses_cap(&pool, "tech").await, 5);
        assert_eq!(invite_ttl_cap_hours(&pool, "tech").await, 168);
        // Per-space override tightens cooking further.
        set(&pool, &space_invite_key("cooking", "max_uses_cap"), "1")
            .await
            .unwrap();
        assert_eq!(invite_max_uses_cap(&pool, "cooking").await, 1);
        assert_eq!(invite_max_uses_cap(&pool, "tech").await, 5);
    }

    /// A stored cap of "0" or a negative value must yield 1, not 0/-N.
    /// Without the `.max(1)` floor, `clamp(1, 0)` in the invitation handler
    /// panics with "min > max" and causes a 500.
    #[tokio::test]
    async fn max_uses_cap_zero_and_negative_are_floored_to_one() {
        let pool = test_database().await;
        // "0" parses to 0 → must be floored to 1.
        set(&pool, INVITE_MAX_USES_CAP, "0").await.unwrap();
        assert_eq!(
            invite_max_uses_cap(&pool, "tech").await,
            1,
            "cap=\"0\" must yield 1, not 0 (clamp(1,0) panics)"
        );
        // "-5" parses to -5 → must be floored to 1.
        set(&pool, INVITE_MAX_USES_CAP, "-5").await.unwrap();
        assert_eq!(
            invite_max_uses_cap(&pool, "tech").await,
            1,
            "cap=\"-5\" must yield 1, not -5"
        );
        // Per-space override of "0" is also floored.
        set(&pool, &space_invite_key("cooking", "max_uses_cap"), "0")
            .await
            .unwrap();
        assert_eq!(
            invite_max_uses_cap(&pool, "cooking").await,
            1,
            "per-space cap=\"0\" must yield 1"
        );
        // A valid positive value passes through unchanged.
        set(&pool, INVITE_MAX_USES_CAP, "10").await.unwrap();
        assert_eq!(
            invite_max_uses_cap(&pool, "tech").await,
            10,
            "positive cap must pass through unchanged"
        );
    }

    #[tokio::test]
    async fn role_at_or_below_ceiling_logic() {
        // reader < author < editor < space-admin
        assert!(role_at_or_below("reader", "editor"));
        assert!(role_at_or_below("author", "editor"));
        assert!(role_at_or_below("editor", "editor"));
        assert!(!role_at_or_below("space-admin", "editor"));
        // Unknown roles never qualify.
        assert!(!role_at_or_below("admin", "editor"));
        assert!(!role_at_or_below("editor", "bogus"));
    }
}
