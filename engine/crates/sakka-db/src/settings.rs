use std::collections::HashMap;

use anyhow::{Context, Result};
use super::Pool;
pub use sakka_content::config::SiteOverrides;

pub const REGISTRATION_OPEN: &str = "registration_open";
pub const DEFAULT_ROLE:       &str = "default_role";
pub const INVITE_TTL_HOURS:   &str = "invite_ttl_hours";

// Invite-policy cascade keys (global defaults). Per-space overrides use the
// namespaced key built by `space_invite_key(slug, leaf)`. Resolution order is
// per-space override -> global default -> hardcoded fallback. The override key
// is set ONLY by an instance admin; a space-admin cannot raise their own ceiling.
pub const INVITE_ROLE_CEILING:  &str = "invite.role_ceiling";   // default "editor"
pub const INVITE_MAX_USES_CAP:  &str = "invite.max_uses_cap";   // default 25
pub const INVITE_TTL_CAP_HOURS: &str = "invite.ttl_cap_hours";  // default 720 (30d)

// Mutable site settings (DB-primary, seeded from sakka.toml on first boot)
pub const SITE_TITLE:          &str = "site.title";
pub const SITE_DESCRIPTION:    &str = "site.description";
pub const SITE_DEFAULT_THEME:  &str = "site.default_theme";
pub const SITE_LOCALE:         &str = "site.locale";
pub const SITE_DATE_FORMAT:    &str = "site.date_format";
pub const SITE_POSTS_PER_PAGE:   &str = "site.posts_per_page";
pub const SITE_DEFAULT_LICENSE:    &str = "site.default_license";
pub const SITE_DEFAULT_VISIBILITY: &str = "site.default_visibility";

// Component config keys
pub const SP_BLUR_AMOUNT:           &str = "component.spoiler.blur_amount";
pub const SP_PLACEHOLDER_BG:        &str = "component.spoiler.placeholder_bg";
pub const SP_PLACEHOLDER_FG:        &str = "component.spoiler.placeholder_fg";
pub const SP_REVEAL_LABEL:          &str = "component.spoiler.reveal_label";
pub const SP_REVEAL_PRESET:         &str = "component.spoiler.reveal_preset";
pub const SP_REVEAL_ICON:           &str = "component.spoiler.reveal_icon";
pub const SP_REVEAL_TRANSLATIONS:   &str = "component.spoiler.reveal_translations";
pub const SP_PLACEHOLDER_PATTERN:   &str = "component.spoiler.placeholder_pattern";
pub const SP_PLACEHOLDER_IMAGE:     &str = "component.spoiler.placeholder_image";

// Carousel component config keys
pub const CR_TRANSITION_SPEED:  &str = "component.carousel.transition_speed";
pub const CR_SHOW_ARROWS:       &str = "component.carousel.show_arrows";
pub const CR_SHOW_DOTS:         &str = "component.carousel.show_dots";
pub const CR_MAX_HEIGHT:        &str = "component.carousel.max_height";
pub const CR_OBJECT_FIT:        &str = "component.carousel.object_fit";

// Compare slider component config keys
pub const CM_HANDLE_COLOR:  &str = "component.compare.handle_color";
pub const CM_HANDLE_WIDTH:  &str = "component.compare.handle_width";
pub const CM_SHOW_LABELS:   &str = "component.compare.show_labels";

// Cards component config keys
pub const CD_SHAPE:     &str = "component.cards.shape";
pub const CD_DEPTH:     &str = "component.cards.depth";
pub const CD_BORDERS:   &str = "component.cards.borders";

// Layout config keys — site-wide
pub const LAYOUT_MAX_WIDTH:       &str = "layout.max_width";
pub const LAYOUT_STICKY_NAV:      &str = "layout.sticky_nav";
pub const LAYOUT_GRID_MIN_WIDTH:  &str = "layout.grid_min_width";

pub const LAYOUT_GRID_MAX_COLUMNS: &str = "layout.grid_max_columns";
pub const LAYOUT_POST_FOLLOWS_PAGE: &str = "layout.post_follows_page";

// Layout config keys — posts
pub const LAYOUT_POST_WIDTH:      &str = "layout.post_width";
pub const LAYOUT_TOC:             &str = "layout.toc";
pub const LAYOUT_SHOW_TAGS:       &str = "layout.show_tags";
pub const LAYOUT_SHOW_DATE:       &str = "layout.show_date";
pub const LAYOUT_SHOW_AUTHOR:     &str = "layout.show_author";

// Home page + footer
pub const HOME_SECTIONS:    &str = "home.sections";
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
pub const SHOW_LICENSE_BADGE:  &str = "site.show_license_badge";

// Contacts page (linktree-style contact/social page)
pub const CONTACTS_LINKS:   &str = "contacts.links";
pub const CONTACTS_PATH:    &str = "contacts.path";
pub const CONTACTS_TITLE:   &str = "contacts.title";
pub const CONTACTS_BIO:     &str = "contacts.bio";
pub const CONTACTS_IN_NAV:  &str = "contacts.in_nav";

// Custom CSS (appended to theme style.css on build) — legacy, migrated to snippets
pub const SITE_CUSTOM_CSS: &str = "site.custom_css";

// Custom JS (injected into pages on build, gated by security.allow_custom_js) — legacy
pub const SITE_CUSTOM_JS: &str = "site.custom_js";

// Custom code snippets (JSON array of {id, name, type, code, enabled, sort_order})
pub const SITE_CUSTOM_SNIPPETS: &str = "site.custom_snippets";

// Header branding (logo, title visibility)
pub const HEADER_LOGO_URL:      &str = "header.logo_url";
pub const HEADER_LOGO_POSITION: &str = "header.logo_position";
pub const HEADER_LOGO_SIZE:     &str = "header.logo_size";
pub const HEADER_SHOW_TITLE:    &str = "header.show_title";

// Crawler / bot policy
pub const CRAWLER_POLICY: &str = "crawler.policy";
pub const CANARY_SECRET:  &str = "crawler.canary_secret";

// Custom crawler flags (only used when policy = "custom")
pub const CRAWLER_SEO_INDEX:  &str = "crawler.seo_index";
pub const CRAWLER_AI_ROBOTS:  &str = "crawler.ai_robots";
pub const CRAWLER_AI_403:     &str = "crawler.ai_403";
pub const CRAWLER_AI_XROBOTS: &str = "crawler.ai_xrobots";
pub const CRAWLER_HONEYPOT:   &str = "crawler.honeypot";
pub const CRAWLER_TARPIT:     &str = "crawler.tarpit";

// Media conversion settings
pub const MEDIA_CONVERT_WEBP:    &str = "media.convert.webp";
pub const MEDIA_CONVERT_AVIF:    &str = "media.convert.avif";
pub const MEDIA_CONVERT_JXL:     &str = "media.convert.jxl";
pub const MEDIA_CONVERT_QUALITY: &str = "media.convert.quality";
pub const MEDIA_CONVERT_VIDEO_THUMBNAILS: &str = "media.convert.video_thumbnails";

// Video transcoding settings (read by the baitai worker via params_json snapshot)
pub const MEDIA_CONVERT_VIDEO_NORMALIZE:  &str = "media.convert.video.normalize";
pub const MEDIA_CONVERT_VIDEO_OPTIMIZE:   &str = "media.convert.video.optimize";
pub const MEDIA_CONVERT_VIDEO_CRF:        &str = "media.convert.video.crf";
pub const MEDIA_CONVERT_VIDEO_AV1:        &str = "media.convert.video.av1";
pub const MEDIA_CONVERT_VIDEO_MAX_HEIGHT: &str = "media.convert.video.max_height";

/// Load current mutable site settings from the DB.
pub async fn get_site_overrides(pool: &Pool) -> Result<SiteOverrides> {
    let non_empty = |v: Option<String>| v.filter(|s| !s.is_empty());
    Ok(SiteOverrides {
        title:          non_empty(get(pool, SITE_TITLE).await?),
        description:    non_empty(get(pool, SITE_DESCRIPTION).await?),
        default_theme:  non_empty(get(pool, SITE_DEFAULT_THEME).await?),
        locale:         non_empty(get(pool, SITE_LOCALE).await?),
        date_format:    non_empty(get(pool, SITE_DATE_FORMAT).await?),
        posts_per_page: get(pool, SITE_POSTS_PER_PAGE).await?
            .as_deref()
            .and_then(|v| v.parse().ok()),
        default_license:     non_empty(get(pool, SITE_DEFAULT_LICENSE).await?),
        default_visibility:  non_empty(get(pool, SITE_DEFAULT_VISIBILITY).await?),
        footer_text:         non_empty(get(pool, SITE_FOOTER_TEXT).await?),
        admin_bar_style:  non_empty(get(pool, ADMIN_BAR_STYLE).await?),
        homepage_theme:   non_empty(get(pool, HOMEPAGE_THEME).await?),
        show_license_footer: get(pool, SHOW_LICENSE_FOOTER).await?.map(|v| v != "false"),
        show_license_badge:  get(pool, SHOW_LICENSE_BADGE).await?.map(|v| v != "false"),
        nav_links:           None, // Nav links are read separately in build_async
        logo_url:         non_empty(get(pool, HEADER_LOGO_URL).await?),
        logo_position:    non_empty(get(pool, HEADER_LOGO_POSITION).await?),
        logo_size:        non_empty(get(pool, HEADER_LOGO_SIZE).await?),
        show_title:       get(pool, HEADER_SHOW_TITLE).await?.map(|v| v != "false"),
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
    let now = chrono::Utc::now().timestamp();
    let ppp = posts_per_page.map(|n| n.to_string()).unwrap_or_default();
    let str_entries: &[(&str, &str)] = &[
        (SITE_TITLE,          title),
        (SITE_DESCRIPTION,    description.unwrap_or("")),
        (SITE_DEFAULT_THEME,  default_theme.unwrap_or("")),
        (SITE_LOCALE,         locale.unwrap_or("")),
        (SITE_DATE_FORMAT,    date_format.unwrap_or("")),
        (SITE_POSTS_PER_PAGE, &ppp),
    ];
    for (key, val) in str_entries {
        sqlx::query(
            crate::sq("UPDATE settings SET value = $1, updated_at = $2 WHERE key = $3 AND updated_at = 0"),
        )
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
    let now = chrono::Utc::now().timestamp();
    sqlx::query(
        crate::sq("INSERT INTO settings (key, value, updated_at) VALUES ($1, $2, $3)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at"),
    )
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
    let now = chrono::Utc::now().timestamp();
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
    let rows: Vec<(String, String)> =
        sqlx::query_as(crate::sq("SELECT key, value FROM settings ORDER BY key ASC"))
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

pub async fn default_role(pool: &Pool) -> Result<String> {
    Ok(get(pool, DEFAULT_ROLE)
        .await?
        .unwrap_or_else(|| "author".to_string()))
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
    pool:        &Pool,
    space_slug:  &str,
    space_leaf:  &str,
    global_key:  &str,
    fallback:    &str,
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
    cascade_get(pool, space_slug, "role_ceiling", INVITE_ROLE_CEILING, "editor").await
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
    cascade_get(pool, space_slug, "ttl_cap_hours", INVITE_TTL_CAP_HOURS, "720")
        .await
        .trim()
        .parse()
        .unwrap_or(720)
}

/// Per-space role rank for ceiling comparison. reader < author < editor < space-admin.
/// Returns None for anything that is not a per-space role (system roles, typos).
fn invite_role_rank(role: &str) -> Option<u8> {
    match role {
        "reader"      => Some(0),
        "author"      => Some(1),
        "editor"      => Some(2),
        "space-admin" => Some(3),
        _             => None,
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
    let int = |v: Option<String>| v.and_then(|s| s.parse::<i64>().ok());
    let boolean = |v: Option<String>| v.map(|s| s.trim() == "true");
    LayoutOverrides {
        max_width:      int(get(pool, LAYOUT_MAX_WIDTH).await.ok().flatten()),
        sticky_nav:     boolean(get(pool, LAYOUT_STICKY_NAV).await.ok().flatten()),
        grid_min_width: int(get(pool, LAYOUT_GRID_MIN_WIDTH).await.ok().flatten()),
        grid_max_columns: int(get(pool, LAYOUT_GRID_MAX_COLUMNS).await.ok().flatten()),
        post_follows_page: boolean(get(pool, LAYOUT_POST_FOLLOWS_PAGE).await.ok().flatten()),
        post_width:     int(get(pool, LAYOUT_POST_WIDTH).await.ok().flatten()),
        toc:            get(pool, LAYOUT_TOC).await.ok().flatten(),
        show_tags:      boolean(get(pool, LAYOUT_SHOW_TAGS).await.ok().flatten()),
        show_date:      boolean(get(pool, LAYOUT_SHOW_DATE).await.ok().flatten()),
        show_author:    boolean(get(pool, LAYOUT_SHOW_AUTHOR).await.ok().flatten()),
    }
}

pub async fn home_sections(pool: &Pool) -> String {
    get(pool, HOME_SECTIONS)
        .await
        .ok()
        .flatten()
        .unwrap_or_else(|| r#"[{"type":"spaces"}]"#.to_string())
}

pub async fn crawler_policy(pool: &Pool) -> String {
    get(pool, CRAWLER_POLICY)
        .await
        .ok()
        .flatten()
        .unwrap_or_else(|| "standard".to_string())
}

/// Load all `crawler.*` settings needed for custom flag resolution.
/// Returns a map of key→value for the crawler namespace.
pub async fn crawler_custom_flags(pool: &Pool) -> HashMap<String, String> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        crate::sq("SELECT key, value FROM settings WHERE key LIKE 'crawler.%'")
    )
        .fetch_all(pool)
        .await
        .unwrap_or_default();
    rows.into_iter().collect()
}

/// Get or auto-generate the canary secret (site-specific key for watermarking).
/// Generated once on first access, then persisted in the settings table.
pub async fn canary_secret(pool: &Pool) -> String {
    if let Ok(Some(secret)) = get(pool, CANARY_SECRET).await
        && !secret.is_empty() {
            return secret;
        }
    // Auto-generate a random secret
    use rand::RngExt;
    let secret: String = rand::rng()
        .sample_iter(&rand::distr::Alphanumeric)
        .take(48)
        .map(char::from)
        .collect();
    let _ = set(pool, CANARY_SECRET, &secret).await;
    secret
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
    let existing = custom_snippets(pool).await;
    if existing != "[]" && !existing.is_empty() {
        return existing;
    }

    let legacy_css = custom_css(pool).await;
    let legacy_js = custom_js(pool).await;
    if legacy_css.is_empty() && legacy_js.is_empty() {
        return "[]".to_string();
    }

    let mut snippets = Vec::new();
    if !legacy_css.is_empty() {
        snippets.push(serde_json::json!({
            "id": uuid::Uuid::new_v4().to_string(),
            "name": "Legacy CSS",
            "type": "css",
            "code": legacy_css,
            "enabled": true,
            "sort_order": 0
        }));
    }
    if !legacy_js.is_empty() {
        snippets.push(serde_json::json!({
            "id": uuid::Uuid::new_v4().to_string(),
            "name": "Legacy JS",
            "type": "js",
            "code": legacy_js,
            "enabled": true,
            "sort_order": 1
        }));
    }

    let json = serde_json::to_string(&snippets).unwrap_or_else(|_| "[]".to_string());
    let _ = set(pool, SITE_CUSTOM_SNIPPETS, &json).await;
    let _ = set(pool, SITE_CUSTOM_CSS, "").await;
    let _ = set(pool, SITE_CUSTOM_JS, "").await;
    json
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
mod tests {
    use super::*;
    use crate::init_in_memory;

    #[tokio::test]
    async fn site_default_visibility_round_trips() {
        let pool = init_in_memory().await.unwrap();
        // The key is seeded as empty by the migration; GET should return no value
        // (empty string → None via non_empty).
        let before = get_site_overrides(&pool).await.unwrap();
        assert!(
            before.default_visibility.is_none(),
            "default_visibility starts as None (empty seeded value)",
        );

        // Persist a non-empty value and confirm GET returns it.
        set(&pool, SITE_DEFAULT_VISIBILITY, "unlisted").await.unwrap();
        let after = get(&pool, SITE_DEFAULT_VISIBILITY).await.unwrap();
        assert_eq!(after.as_deref(), Some("unlisted"));

        let overrides = get_site_overrides(&pool).await.unwrap();
        assert_eq!(
            overrides.default_visibility.as_deref(), Some("unlisted"),
            "get_site_overrides must surface the persisted default_visibility",
        );

        // Clearing back to empty → None again.
        set(&pool, SITE_DEFAULT_VISIBILITY, "").await.unwrap();
        let cleared = get_site_overrides(&pool).await.unwrap();
        assert!(
            cleared.default_visibility.is_none(),
            "clearing to empty string yields None from get_site_overrides",
        );
    }

    #[tokio::test]
    async fn test_get_unknown_key_returns_none() {
        let pool = init_in_memory().await.unwrap();
        assert!(get(&pool, "nonexistent_key").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_set_and_get_round_trip() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, "custom_key", "hello world").await.unwrap();
        let val = get(&pool, "custom_key").await.unwrap().expect("must exist");
        assert_eq!(val, "hello world");
    }

    #[tokio::test]
    async fn test_set_overwrites_existing_value() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, REGISTRATION_OPEN, "false").await.unwrap();
        set(&pool, REGISTRATION_OPEN, "true").await.unwrap();
        let val = get(&pool, REGISTRATION_OPEN).await.unwrap().unwrap();
        assert_eq!(val, "true");
    }

    #[tokio::test]
    async fn test_get_all_contains_seeded_defaults() {
        let pool = init_in_memory().await.unwrap();
        let all = get_all(&pool).await.unwrap();
        assert_eq!(all.get(REGISTRATION_OPEN).map(|s| s.as_str()), Some("false"));
        assert_eq!(all.get(DEFAULT_ROLE).map(|s| s.as_str()), Some("author"));
        assert_eq!(all.get(INVITE_TTL_HOURS).map(|s| s.as_str()), Some("72"));
    }

    #[tokio::test]
    async fn test_registration_open_parses_false() {
        let pool = init_in_memory().await.unwrap();
        assert!(!registration_open(&pool).await.unwrap());
    }

    #[tokio::test]
    async fn test_registration_open_parses_true() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, REGISTRATION_OPEN, "true").await.unwrap();
        assert!(registration_open(&pool).await.unwrap());
    }

    #[tokio::test]
    async fn test_invite_ttl_hours_parses_u64() {
        let pool = init_in_memory().await.unwrap();
        assert_eq!(invite_ttl_hours(&pool).await.unwrap(), 72);
    }

    #[tokio::test]
    async fn test_invite_ttl_hours_custom_value() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, INVITE_TTL_HOURS, "168").await.unwrap();
        assert_eq!(invite_ttl_hours(&pool).await.unwrap(), 168);
    }

    #[tokio::test]
    async fn test_sql_injection_in_key() {
        let pool = init_in_memory().await.unwrap();
        let injection = "'; DROP TABLE settings; --";
        set(&pool, injection, "value").await.unwrap();
        // Table must survive.
        let val = get(&pool, injection).await.unwrap().expect("must find injected key");
        assert_eq!(val, "value");
        // Other keys must be unaffected.
        assert!(get(&pool, REGISTRATION_OPEN).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn test_sql_injection_in_value() {
        let pool = init_in_memory().await.unwrap();
        let injection = "'; DROP TABLE settings; --";
        set(&pool, "test_key", injection).await.unwrap();
        let val = get(&pool, "test_key").await.unwrap().expect("must exist");
        assert_eq!(val, injection);
    }

    #[tokio::test]
    async fn test_seed_site_settings_seeds_on_first_run() {
        let pool = init_in_memory().await.unwrap();
        seed_site_settings(&pool, "My Blog", Some("A blog"), None, None, None, Some(10))
            .await
            .unwrap();
        let overrides = get_site_overrides(&pool).await.unwrap();
        assert_eq!(overrides.title.as_deref(), Some("My Blog"));
        assert_eq!(overrides.description.as_deref(), Some("A blog"));
        assert_eq!(overrides.posts_per_page, Some(10));
    }

    #[tokio::test]
    async fn test_seed_site_settings_does_not_overwrite_user_changes() {
        let pool = init_in_memory().await.unwrap();
        // Simulate user setting the title via PUT /settings
        set(&pool, SITE_TITLE, "User Title").await.unwrap();
        // Seed should NOT overwrite because updated_at is now > 0
        seed_site_settings(&pool, "TOML Title", None, None, None, None, None)
            .await
            .unwrap();
        let overrides = get_site_overrides(&pool).await.unwrap();
        assert_eq!(overrides.title.as_deref(), Some("User Title"));
    }

    #[tokio::test]
    async fn layout_overrides_absent_by_default() {
        // Fresh instance: no layout.* rows (the 0061 migration removed any
        // factory seeds) → everything inherits.
        let pool = init_in_memory().await.unwrap();
        assert_eq!(layout_overrides(&pool).await, LayoutOverrides::default());
    }

    #[tokio::test]
    async fn layout_overrides_present_after_set_absent_after_delete() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, LAYOUT_STICKY_NAV, "true").await.unwrap();
        set(&pool, LAYOUT_MAX_WIDTH, "60").await.unwrap();
        let ov = layout_overrides(&pool).await;
        assert_eq!(ov.sticky_nav, Some(true));
        assert_eq!(ov.max_width, Some(60));
        assert_eq!(ov.toc, None, "untouched keys stay inherited");

        delete(&pool, LAYOUT_STICKY_NAV).await.unwrap();
        assert_eq!(layout_overrides(&pool).await.sticky_nav, None);
    }

    #[tokio::test]
    async fn test_get_site_overrides_returns_none_for_empty_values() {
        let pool = init_in_memory().await.unwrap();
        // All site.* keys start as empty strings in migration
        let overrides = get_site_overrides(&pool).await.unwrap();
        assert!(overrides.title.is_none());
        assert!(overrides.default_theme.is_none());
    }

    #[tokio::test]
    async fn test_get_all_export_round_trip() {
        let pool = init_in_memory().await.unwrap();
        // Customize some settings
        set(&pool, SITE_TITLE, "My Wiki").await.unwrap();
        set(&pool, LAYOUT_MAX_WIDTH, "60").await.unwrap();
        set(&pool, SP_BLUR_AMOUNT, "12").await.unwrap();

        // Export all
        let exported = get_all(&pool).await.unwrap();
        assert_eq!(exported.get(SITE_TITLE).unwrap(), "My Wiki");
        assert_eq!(exported.get(LAYOUT_MAX_WIDTH).unwrap(), "60");
        assert_eq!(exported.get(SP_BLUR_AMOUNT).unwrap(), "12");

        // Simulate import into a fresh DB
        let pool2 = init_in_memory().await.unwrap();
        for (key, value) in &exported {
            set(&pool2, key, value).await.unwrap();
        }

        let reimported = get_all(&pool2).await.unwrap();
        assert_eq!(reimported.get(SITE_TITLE).unwrap(), "My Wiki");
        assert_eq!(reimported.get(LAYOUT_MAX_WIDTH).unwrap(), "60");
        assert_eq!(reimported.get(SP_BLUR_AMOUNT).unwrap(), "12");
    }

    #[tokio::test]
    async fn test_import_overwrites_existing() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, SITE_TITLE, "Original").await.unwrap();

        // Import overwrites
        set(&pool, SITE_TITLE, "Imported").await.unwrap();
        let val = get(&pool, SITE_TITLE).await.unwrap().unwrap();
        assert_eq!(val, "Imported");
    }

    #[tokio::test]
    async fn test_import_adds_new_keys() {
        let pool = init_in_memory().await.unwrap();
        // Import a key that doesn't exist in defaults
        set(&pool, "custom.imported.key", "hello").await.unwrap();
        let val = get(&pool, "custom.imported.key").await.unwrap().unwrap();
        assert_eq!(val, "hello");
    }

    #[tokio::test]
    async fn test_set_batch_inserts_and_upserts() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, SITE_TITLE, "Original").await.unwrap();

        let entries = vec![
            (SITE_TITLE, "Batch Title"),
            (SITE_DESCRIPTION, "Batch Desc"),
            ("custom.batch", "value"),
        ];
        let count = set_batch(&pool, &entries).await.unwrap();
        assert_eq!(count, 3);

        assert_eq!(get(&pool, SITE_TITLE).await.unwrap().unwrap(), "Batch Title");
        assert_eq!(get(&pool, SITE_DESCRIPTION).await.unwrap().unwrap(), "Batch Desc");
        assert_eq!(get(&pool, "custom.batch").await.unwrap().unwrap(), "value");
    }

    #[tokio::test]
    async fn test_custom_snippets_default_empty() {
        let pool = init_in_memory().await.unwrap();
        assert_eq!(custom_snippets(&pool).await, "[]");
    }

    #[tokio::test]
    async fn test_custom_snippets_round_trip() {
        let pool = init_in_memory().await.unwrap();
        let snippets = r#"[{"id":"1","name":"Test","type":"css","code":"body{}","enabled":true,"sort_order":0}]"#;
        set(&pool, SITE_CUSTOM_SNIPPETS, snippets).await.unwrap();
        assert_eq!(custom_snippets(&pool).await, snippets);
    }

    #[tokio::test]
    async fn test_custom_snippets_migration_from_css() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, SITE_CUSTOM_CSS, "body { color: red; }").await.unwrap();
        let result = custom_snippets_migrated(&pool).await;
        let parsed: Vec<serde_json::Value> = serde_json::from_str(&result).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0]["name"], "Legacy CSS");
        assert_eq!(parsed[0]["type"], "css");
        assert_eq!(parsed[0]["code"], "body { color: red; }");
        assert_eq!(parsed[0]["enabled"], true);
        // Legacy key should be cleared
        assert_eq!(custom_css(&pool).await, "");
    }

    #[tokio::test]
    async fn test_custom_snippets_migration_from_both() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, SITE_CUSTOM_CSS, ".foo{}").await.unwrap();
        set(&pool, SITE_CUSTOM_JS, "alert(1)").await.unwrap();
        let result = custom_snippets_migrated(&pool).await;
        let parsed: Vec<serde_json::Value> = serde_json::from_str(&result).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0]["type"], "css");
        assert_eq!(parsed[1]["type"], "js");
        // Both legacy keys cleared
        assert_eq!(custom_css(&pool).await, "");
        assert_eq!(custom_js(&pool).await, "");
    }

    #[tokio::test]
    async fn test_custom_snippets_migration_idempotent() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, SITE_CUSTOM_CSS, ".test{}").await.unwrap();
        let first = custom_snippets_migrated(&pool).await;
        let second = custom_snippets_migrated(&pool).await;
        assert_eq!(first, second);
    }

    #[tokio::test]
    async fn test_custom_snippets_no_migration_when_exists() {
        let pool = init_in_memory().await.unwrap();
        let existing = r#"[{"id":"x","name":"Existing","type":"css","code":"ok","enabled":true,"sort_order":0}]"#;
        set(&pool, SITE_CUSTOM_SNIPPETS, existing).await.unwrap();
        set(&pool, SITE_CUSTOM_CSS, "should-not-migrate").await.unwrap();
        let result = custom_snippets_migrated(&pool).await;
        assert_eq!(result, existing);
        // Legacy CSS should NOT be cleared since snippets already existed
        assert_eq!(custom_css(&pool).await, "should-not-migrate");
    }

    #[tokio::test]
    async fn test_custom_css_default_empty() {
        let pool = init_in_memory().await.unwrap();
        assert_eq!(custom_css(&pool).await, "");
    }

    #[tokio::test]
    async fn test_custom_css_round_trip() {
        let pool = init_in_memory().await.unwrap();
        let css = ":root { --accent: red; }\n.site-nav { background: blue; }";
        set(&pool, SITE_CUSTOM_CSS, css).await.unwrap();
        assert_eq!(custom_css(&pool).await, css);
    }

    #[tokio::test]
    async fn test_set_batch_empty_is_noop() {
        let pool = init_in_memory().await.unwrap();
        let count = set_batch(&pool, &[]).await.unwrap();
        assert_eq!(count, 0);
    }
}

#[cfg(test)]
mod invite_policy_tests {
    use super::*;
    use crate::init_in_memory;

    #[tokio::test]
    async fn role_ceiling_defaults_to_editor() {
        let pool = init_in_memory().await.unwrap();
        assert_eq!(invite_role_ceiling(&pool, "tech").await, "editor");
    }

    #[tokio::test]
    async fn customization_policy_defaults_true_is_space_scoped_and_fails_closed() {
        let pool = init_in_memory().await.unwrap();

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
        let pool = init_in_memory().await.unwrap();
        // Global default raised to author.
        set(&pool, INVITE_ROLE_CEILING, "author").await.unwrap();
        assert_eq!(invite_role_ceiling(&pool, "tech").await, "author");
        // Per-space override on tech raises it to space-admin; cooking still inherits.
        set(&pool, &space_invite_key("tech", "role_ceiling"), "space-admin").await.unwrap();
        assert_eq!(invite_role_ceiling(&pool, "tech").await, "space-admin");
        assert_eq!(invite_role_ceiling(&pool, "cooking").await, "author");
    }

    #[tokio::test]
    async fn caps_default_and_override() {
        let pool = init_in_memory().await.unwrap();
        // Defaults.
        assert_eq!(invite_max_uses_cap(&pool, "tech").await, 25);
        assert_eq!(invite_ttl_cap_hours(&pool, "tech").await, 720);
        // Global cap override.
        set(&pool, INVITE_MAX_USES_CAP, "5").await.unwrap();
        set(&pool, INVITE_TTL_CAP_HOURS, "168").await.unwrap();
        assert_eq!(invite_max_uses_cap(&pool, "tech").await, 5);
        assert_eq!(invite_ttl_cap_hours(&pool, "tech").await, 168);
        // Per-space override tightens cooking further.
        set(&pool, &space_invite_key("cooking", "max_uses_cap"), "1").await.unwrap();
        assert_eq!(invite_max_uses_cap(&pool, "cooking").await, 1);
        assert_eq!(invite_max_uses_cap(&pool, "tech").await, 5);
    }

    /// A stored cap of "0" or a negative value must yield 1, not 0/-N.
    /// Without the `.max(1)` floor, `clamp(1, 0)` in the invitation handler
    /// panics with "min > max" and causes a 500.
    #[tokio::test]
    async fn max_uses_cap_zero_and_negative_are_floored_to_one() {
        let pool = init_in_memory().await.unwrap();
        // "0" parses to 0 → must be floored to 1.
        set(&pool, INVITE_MAX_USES_CAP, "0").await.unwrap();
        assert_eq!(invite_max_uses_cap(&pool, "tech").await, 1,
            "cap=\"0\" must yield 1, not 0 (clamp(1,0) panics)");
        // "-5" parses to -5 → must be floored to 1.
        set(&pool, INVITE_MAX_USES_CAP, "-5").await.unwrap();
        assert_eq!(invite_max_uses_cap(&pool, "tech").await, 1,
            "cap=\"-5\" must yield 1, not -5");
        // Per-space override of "0" is also floored.
        set(&pool, &space_invite_key("cooking", "max_uses_cap"), "0").await.unwrap();
        assert_eq!(invite_max_uses_cap(&pool, "cooking").await, 1,
            "per-space cap=\"0\" must yield 1");
        // A valid positive value passes through unchanged.
        set(&pool, INVITE_MAX_USES_CAP, "10").await.unwrap();
        assert_eq!(invite_max_uses_cap(&pool, "tech").await, 10,
            "positive cap must pass through unchanged");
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
