/**
 * Hand-authored search indexes for the settings hub (instance scope,
 * pages/settings/*.vue) and the editor settings surface (user scope,
 * EditorSettingsDialog.vue). Labels/descriptions resolve through the
 * caller's i18n composer so entries stay correct across locales; most
 * reuse each field's existing label/hint keys rather than duplicating
 * copy (new copy only exists under `settings.searchIndex.*`, for fields
 * that have no owning page of their own).
 *
 * search-index.test.ts is the point of this module: it walks
 * SETTINGS_MANIFEST and asserts every relevant key is named in some
 * entry's `covers` array. EditorSettingsDialog's old hand-rolled
 * `settingsIndex` (23 entries) had no such guarantee and silently missed
 * `editor_fab_visible` after it was added to the manifest — a manifest
 * key added without a matching index entry now fails the test suite
 * instead of just being unfindable.
 */
import type { SettingsSearchEntry } from '@/components/settings/SettingsSearch.vue'
import { SETTINGS_MANIFEST, type SettingsManifestType, type SettingsManifestEntry } from '@/api/generated/settings-manifest'

// vue-i18n's ComposerTranslation is a family of overloads (plurals, named
// interpolation, TranslateOptions<Locales>) generic over the exact message
// schema and locale literal — it's designed to be *inferred* at a `useI18n()`
// call site, not written out as a standalone parameter type: a bare
// `ComposerTranslation` defaults `Locales` to `'en-US'`, which doesn't
// structurally match a real composer built with `createI18n({ locale: 'en' })`
// (this project's only locale), and widening that generic just moves the
// mismatch to the opposite direction (an overload parameter is contravariant,
// so neither wider nor narrower satisfies both a component's `useI18n().t`
// and the test file's `i18n.global.t` at once). Every call in this module
// only ever passes a single string key, so `Translate` models exactly that —
// any real ComposerTranslation is structurally assignable to it.
type Translate = (key: string) => string

/** A search index entry plus the manifest keys it represents. `covers` is
 *  not part of SettingsSearchEntry — SettingsSearch.vue never reads it,
 *  only the parity gates below do — but SettingsIndexEntry[] is still
 *  assignable wherever SettingsSearchEntry[] is expected (e.g. SettingsShell's
 *  `searchIndex` prop). */
export interface SettingsIndexEntry extends SettingsSearchEntry {
  covers: string[]
}

/** A hand-verified real-world range for a numeric field, used to render an
 *  informative typeChip ("10–24 px") instead of the generic "number". */
interface CuratedRange {
  min: number
  max: number
  unit: string
}

/**
 * Derives a result-row typeChip from a manifest field's `kind`.
 *
 * bool -> "on / off", enum -> "choice", str/json -> omitted (no chip).
 * uint/int/float render as the generic "number" UNLESS the caller supplies
 * a curated range: the manifest's own `min`/`max` are the Rust storage
 * type's ceiling (e.g. a `u8` field reports `max: 255`), not a curated UI
 * range — font-size's manifest bound is `max: 255` while the real
 * RangeSlider clamps to 10-24. Trusting the raw manifest bound would
 * produce a misleading chip, so a range is only rendered when a caller
 * who has verified the real control's bounds provides one explicitly.
 */
export function typeChipFor(type: SettingsManifestType, range?: CuratedRange): string | undefined {
  switch (type.kind) {
    case 'bool':
      return 'on / off'
    case 'enum':
      return 'choice'
    case 'uint':
    case 'int':
    case 'float':
      if (!range) return 'number'
      // "50%" not "50 %" (matches MediaSettings.vue's inline `${n}%` convention);
      // word-like units ("px", "ms", "hrs") keep the separating space.
      return range.unit === '%' ? `${range.min}–${range.max}%` : `${range.min}–${range.max} ${range.unit}`
    case 'str':
    case 'json':
      return undefined
  }
}

// Widened to Map<string, ...> explicitly: SETTINGS_MANIFEST is `as const`, so
// `entry.key`'s inferred type is the union of every literal key string, not
// `string` — without this annotation, Map.get() would reject a plain
// `string` argument (chipFor's `key` param) since the union is narrower.
const manifestByKey: Map<string, SettingsManifestEntry> = new Map(SETTINGS_MANIFEST.map(entry => [entry.key, entry]))

/** typeChipFor() driven straight off the manifest entry for `key` — the
 *  "cheap" path for entries whose covers[0] is the field to derive from.
 *  Unknown keys (git settings, which aren't manifest-backed) return
 *  undefined rather than throwing, since a handful of hub entries
 *  legitimately cover no manifest key at all. */
function chipFor(key: string, range?: CuratedRange): string | undefined {
  const entry = manifestByKey.get(key)
  return entry ? typeChipFor(entry.type, range) : undefined
}

// ─────────────────────────────────────────────────────────────────────────
// Instance index (admin settings hub)
// ─────────────────────────────────────────────────────────────────────────

// Rail labels for pages/settings/sections.ts's registered ids (including
// "branding", added there once BrandingSettings.vue absorbed
// HomeSectionsPage.vue's header/footer cards). sections.ts itself hardcodes
// these labels rather than localizing them, so this mirrors that rather
// than inventing new i18n coverage sections.ts doesn't have.
const HUB_SECTION_LABELS: Record<string, string> = {
  general: 'General',
  content: 'Content',
  branding: 'Branding',
  git: 'Versions',
  media: 'Media',
  integrations: 'Integrations',
  security: 'Security',
  'bot-protection': 'Bot Protection',
}

function hubEntries(t: Translate): SettingsIndexEntry[] {
  return [
    // ── General (pages/settings/GeneralSettings.vue) ──────────────────
    { id: 'site-title', sectionId: 'general', label: t('settings.generalSettings.identity.siteTitleLabel'), covers: ['site.title'] },
    { id: 'base-url', sectionId: 'general', label: t('settings.generalSettings.identity.baseUrlLabel'), description: t('settings.generalSettings.identity.baseUrlHint'), covers: ['base_url'] },
    { id: 'site-description', sectionId: 'general', label: t('settings.generalSettings.identity.descriptionLabel'), description: t('settings.generalSettings.identity.descriptionHint'), covers: ['site.description'] },
    { id: 'site-language', sectionId: 'general', label: t('settings.generalSettings.language.siteLanguageLabel'), description: t('settings.generalSettings.language.siteLanguageHint'), covers: ['site.locale'] },
    { id: 'date-style', sectionId: 'general', label: t('settings.generalSettings.language.dateStyleLabel'), description: t('settings.generalSettings.language.dateStyleHint'), covers: ['site.date_format'] },
    { id: 'registration-open', sectionId: 'general', label: t('settings.generalSettings.registration.openLabel'), description: t('settings.generalSettings.registration.openHint'), typeChip: chipFor('registration_open'), covers: ['registration_open'] },
    { id: 'default-role', sectionId: 'general', label: t('settings.generalSettings.registration.defaultRoleLabel'), description: t('settings.generalSettings.registration.defaultRoleHint'), typeChip: chipFor('default_role'), covers: ['default_role'] },
    { id: 'invite-lifetime', sectionId: 'general', label: t('settings.generalSettings.registration.inviteLifetimeLabel'), description: t('settings.generalSettings.registration.inviteLifetimeHint'), typeChip: chipFor('invite_ttl_hours', { min: 1, max: 8760, unit: 'hrs' }), covers: ['invite_ttl_hours'] },
    { id: 'export-import', sectionId: 'general', label: t('settings.generalSettings.exportImport.title'), description: t('settings.generalSettings.exportImport.hint'), keywords: ['backup', 'restore', 'json'], covers: [] },

    // ── Content (pages/settings/ContentSettings.vue) ──────────────────
    { id: 'site-theme', sectionId: 'content', label: t('settings.contentSettings.themes.siteThemeLabel'), description: t('settings.contentSettings.themes.siteThemeHint'), covers: ['site.default_theme'] },
    { id: 'homepage-theme', sectionId: 'content', label: t('settings.contentSettings.themes.homepageThemeLabel'), description: t('settings.contentSettings.themes.homepageThemeHint'), covers: ['site.homepage_theme'] },
    { id: 'posts-per-page', sectionId: 'content', label: t('settings.contentSettings.defaults.postsPerPageLabel'), description: t('settings.contentSettings.defaults.postsPerPageHint'), typeChip: chipFor('site.posts_per_page', { min: 1, max: 100, unit: 'posts' }), covers: ['site.posts_per_page'] },
    { id: 'default-license', sectionId: 'content', label: t('settings.contentSettings.defaults.defaultLicenseLabel'), description: t('settings.contentSettings.defaults.defaultLicenseHint'), covers: ['site.default_license'] },
    { id: 'default-visibility', sectionId: 'content', label: t('settings.contentSettings.defaults.defaultVisibilityLabel'), description: t('settings.contentSettings.defaults.defaultVisibilityHint'), typeChip: chipFor('site.default_visibility'), covers: ['site.default_visibility'] },
    { id: 'show-license-footer', sectionId: 'content', label: t('settings.contentSettings.license.showFooterLabel'), description: t('settings.contentSettings.license.showFooterHint'), typeChip: chipFor('site.show_license_footer'), covers: ['site.show_license_footer'] },
    { id: 'show-license-badge', sectionId: 'content', label: t('settings.contentSettings.license.showBadgeLabel'), description: t('settings.contentSettings.license.showBadgeHint'), typeChip: chipFor('site.show_license_badge'), covers: ['site.show_license_badge'] },
    { id: 'tinymist-lsp', sectionId: 'content', label: t('settings.contentSettings.editor.tinymistLabel'), description: t('settings.contentSettings.editor.tinymistHint'), keywords: ['lsp', 'diagnostics', 'autocomplete'], typeChip: chipFor('editor.tinymist_lsp'), covers: ['editor.tinymist_lsp'] },

    // ── Branding (site.*/header.* manifest keys; pages/settings/BrandingSettings.vue).
    //    logo_url/logo_position/logo_size/show_title/footer_text/admin_bar_style
    //    are edited directly there; nav_links and custom_snippets keep their
    //    own dedicated editors (HomeSectionsPage.vue's Header tab,
    //    SnippetsPage.vue) and only cross-link from the Branding page. ────
    { id: 'logo', sectionId: 'branding', label: t('settings.brandingSettings.identity.logoUrlLabel'), description: t('settings.brandingSettings.identity.logoUrlHint'), keywords: ['position', 'size', 'left', 'right', 'small', 'medium', 'large'], covers: ['header.logo_url', 'header.logo_position', 'header.logo_size'] },
    { id: 'show-site-title', sectionId: 'branding', label: t('settings.brandingSettings.identity.showTitleLabel'), typeChip: chipFor('header.show_title'), covers: ['header.show_title'] },
    { id: 'nav-links', sectionId: 'branding', label: t('pages.homeSectionsPage.navigation'), description: t('pages.homeSectionsPage.navigationHint'), covers: ['site.nav_links'] },
    { id: 'footer-text', sectionId: 'branding', label: t('settings.brandingSettings.identity.footerTextLabel'), description: t('settings.brandingSettings.identity.footerTextHint'), covers: ['site.footer_text'] },
    { id: 'custom-snippets', sectionId: 'branding', label: t('pages.snippetsPage.title'), description: t('pages.snippetsPage.emptyHint'), keywords: ['css', 'javascript', 'js', 'code injection'], covers: ['site.custom_snippets'] },
    { id: 'admin-bar-style', sectionId: 'branding', label: t('settings.brandingSettings.identity.adminBarStyleLabel'), description: t('settings.brandingSettings.identity.adminBarStyleHint'), typeChip: chipFor('site.admin_bar_style'), covers: ['site.admin_bar_style'] },

    // ── Versions (pages/settings/GitSettings.vue; not manifest-backed —
    //    git config lives outside the generic settings KV store) ──────
    { id: 'git-autosave', sectionId: 'git', label: t('settings.gitSettings.versionHistory.autoSaveLabel'), description: t('settings.gitSettings.versionHistory.autoSaveHint'), typeChip: 'on / off', covers: [] },
    { id: 'git-remotes', sectionId: 'git', label: t('settings.gitSettings.remotes.title'), description: t('settings.gitSettings.remotes.description'), covers: [] },
    { id: 'git-backup', sectionId: 'git', label: t('settings.gitSettings.backup.title'), keywords: ['remote', 'push', 'sync'], covers: [] },

    // ── Media (pages/settings/MediaSettings.vue) ───────────────────────
    { id: 'media-webp', sectionId: 'media', label: 'WebP', description: t('settings.mediaSettings.imageConversion.webpHint'), typeChip: chipFor('media.convert.webp'), covers: ['media.convert.webp'] },
    { id: 'media-avif', sectionId: 'media', label: 'AVIF', description: t('settings.mediaSettings.imageConversion.avifHint'), typeChip: chipFor('media.convert.avif'), covers: ['media.convert.avif'] },
    { id: 'media-jxl', sectionId: 'media', label: 'JPEG XL', description: t('settings.mediaSettings.imageConversion.jxlHint'), typeChip: chipFor('media.convert.jxl'), covers: ['media.convert.jxl'] },
    { id: 'media-quality', sectionId: 'media', label: t('settings.mediaSettings.imageConversion.qualityLabel'), description: t('settings.mediaSettings.imageConversion.qualityHint'), typeChip: chipFor('media.convert.quality', { min: 50, max: 100, unit: '%' }), covers: ['media.convert.quality'] },
    { id: 'video-thumbnails', sectionId: 'media', label: t('settings.mediaSettings.videoProcessing.thumbnailsLabel'), description: t('settings.mediaSettings.videoProcessing.thumbnailsHint'), typeChip: chipFor('media.convert.video_thumbnails'), covers: ['media.convert.video_thumbnails'] },
    { id: 'video-normalize', sectionId: 'media', label: t('settings.mediaSettings.videoTranscoding.normalizeLabel'), description: t('settings.mediaSettings.videoTranscoding.normalizeHint'), typeChip: chipFor('media.convert.video.normalize'), covers: ['media.convert.video.normalize'] },
    { id: 'video-optimize', sectionId: 'media', label: t('settings.mediaSettings.videoTranscoding.optimizeLabel'), description: t('settings.mediaSettings.videoTranscoding.optimizeHint'), typeChip: chipFor('media.convert.video.optimize'), covers: ['media.convert.video.optimize'] },
    { id: 'video-av1', sectionId: 'media', label: t('settings.mediaSettings.videoTranscoding.av1Label'), description: t('settings.mediaSettings.videoTranscoding.av1Hint'), typeChip: chipFor('media.convert.video.av1'), covers: ['media.convert.video.av1'] },
    { id: 'video-crf', sectionId: 'media', label: t('settings.mediaSettings.videoTranscoding.crfLabel'), description: t('settings.mediaSettings.videoTranscoding.crfHint'), keywords: ['compression'], typeChip: chipFor('media.convert.video.crf'), covers: ['media.convert.video.crf'] },
    { id: 'video-max-height', sectionId: 'media', label: t('settings.mediaSettings.videoTranscoding.maxHeightLabel'), description: t('settings.mediaSettings.videoTranscoding.maxHeightHint'), typeChip: chipFor('media.convert.video.max_height', { min: 0, max: 4320, unit: 'px' }), covers: ['media.convert.video.max_height'] },

    // ── Integrations (pages/settings/IntegrationsSettings.vue for the
    //    reputation providers' credentials and the GeoIP allow/block country
    //    lists; security.ip_reputation_*/block_tor/block_vpn remain
    //    FirewallPage.vue's "Automated blocking"/level/Tor/VPN controls —
    //    a separate top-level nav page, but the same manifest section. Those
    //    four entries carry `route: '/admin/firewall'` since their control
    //    isn't in this shell's DOM at all — a same-page scroll-jump could
    //    never resolve them, so the jump handler navigates there instead.
    //    The master switch (ip-reputation-enabled) lives on the Dashboard
    //    tab; the level/Tor/VPN controls (ip-reputation-threshold, block-tor,
    //    block-vpn) will live on the Automated tab once it's built — until
    //    then they route to the Dashboard too, same as before tabs existed.) ──
    { id: 'abuseipdb', sectionId: 'integrations', label: 'AbuseIPDB', description: t('settings.integrationsSettings.abuseipdb.subtitle'), keywords: ['api key', 'ip abuse', 'confidence score'], covers: ['security.abuseipdb_key'] },
    { id: 'crowdsec', sectionId: 'integrations', label: 'CrowdSec', description: t('settings.integrationsSettings.crowdsec.subtitle'), keywords: ['api url', 'bouncer key'], covers: ['security.crowdsec_url', 'security.crowdsec_key'] },
    { id: 'geoip-path', sectionId: 'integrations', label: t('settings.integrationsSettings.geoip.mmdbPathLabel'), description: t('settings.integrationsSettings.geoip.subtitle'), keywords: ['mmdb', 'maxmind', 'geoip database'], covers: ['geoip.mmdb_path'] },
    { id: 'getipintel', sectionId: 'integrations', label: 'GetIPIntel', description: t('settings.integrationsSettings.getipintel.subtitle'), keywords: ['proxy', 'vpn detection', 'email'], covers: ['security.getipintel_email'] },
    { id: 'ip-reputation-enabled', sectionId: 'integrations', label: t('pages.firewallPage.masterSwitchAriaLabel'), description: t('pages.firewallPage.masterSwitchHint'), typeChip: chipFor('security.ip_reputation_enabled'), route: '/admin/firewall', covers: ['security.ip_reputation_enabled'] },
    { id: 'ip-reputation-threshold', sectionId: 'integrations', label: t('pages.firewallPage.levelGroupLabel'), keywords: ['confidence score', 'threshold', 'abuseipdb'], typeChip: chipFor('security.ip_reputation_threshold', { min: 0, max: 100, unit: '%' }), route: '/admin/firewall', covers: ['security.ip_reputation_threshold'] },
    { id: 'block-tor', sectionId: 'integrations', label: t('pages.firewallPage.torTitle'), description: t('pages.firewallPage.torHint'), typeChip: chipFor('security.block_tor'), route: '/admin/firewall', covers: ['security.block_tor'] },
    { id: 'block-vpn', sectionId: 'integrations', label: t('pages.firewallPage.vpnTitle'), description: t('pages.firewallPage.vpnHint'), typeChip: chipFor('security.block_vpn'), route: '/admin/firewall', covers: ['security.block_vpn'] },
    { id: 'geoip-countries', sectionId: 'integrations', label: t('settings.searchIndex.countryFiltering.label'), description: t('settings.searchIndex.countryFiltering.description'), keywords: ['iso code', 'allowlist', 'blocklist'], covers: ['geoip.blocked_countries', 'geoip.allowed_countries'] },

    // ── Security (pages/settings/SecuritySettings.vue) ─────────────────
    { id: 'mac-config', sectionId: 'security', label: t('settings.securitySettings.acp.title'), description: t('settings.securitySettings.acp.hint'), keywords: ['zones', 'wan', 'lan', 'local', 'mfa', 'role policy'], covers: ['security.mac_config'] },

    // ── Bot Protection (pages/settings/BotProtectionSettings.vue) ──────
    { id: 'bot-protection-policy', sectionId: 'bot-protection', label: t('settings.botProtectionSettings.title'), description: t('settings.botProtectionSettings.subtitle'), keywords: ['open', 'standard', 'restrictive', 'lockdown', 'custom', 'tier', 'crawler'], typeChip: chipFor('crawler.policy'), covers: ['crawler.policy'] },
    {
      id: 'bot-protection-flags',
      sectionId: 'bot-protection',
      label: t('settings.searchIndex.customProtectionFlags.label'),
      description: t('settings.searchIndex.customProtectionFlags.description'),
      keywords: [
        t('settings.botProtectionSettings.flags.seoIndex.label'),
        t('settings.botProtectionSettings.flags.aiRobots.label'),
        t('settings.botProtectionSettings.flags.ai403.label'),
        t('settings.botProtectionSettings.flags.aiXRobots.label'),
      ],
      covers: ['crawler.seo_index', 'crawler.ai_robots', 'crawler.ai_403', 'crawler.ai_xrobots'],
    },
    {
      id: 'bot-protection-honeypot',
      sectionId: 'bot-protection',
      label: t('settings.searchIndex.honeypotTarpitCanary.label'),
      description: t('settings.searchIndex.honeypotTarpitCanary.description'),
      keywords: [
        t('settings.botProtectionSettings.flags.honeypot.label'),
        t('settings.botProtectionSettings.flags.tarpit.label'),
        t('settings.botProtectionSettings.canary.title'),
      ],
      covers: ['crawler.honeypot', 'crawler.tarpit', 'crawler.canary_secret'],
    },
  ]
}

/** Builds the instance-scope search index for the admin settings hub. */
export function buildInstanceIndex(t: Translate): SettingsIndexEntry[] {
  return hubEntries(t).map(entry => ({
    ...entry,
    sectionLabel: HUB_SECTION_LABELS[entry.sectionId] ?? entry.sectionId,
  }))
}

// ─────────────────────────────────────────────────────────────────────────
// Editor index (EditorSettingsDialog.vue / AppearanceSettings.vue)
// ─────────────────────────────────────────────────────────────────────────

function editorEntries(t: Translate): SettingsIndexEntry[] {
  return [
    // ── Layout ──────────────────────────────────────────────────────────
    { id: 'outline-position', sectionId: 'layout', label: t('editor.editorSettingsDialog.si.outlinePosition.label'), description: t('editor.editorSettingsDialog.si.outlinePosition.desc'), keywords: ['left', 'right', 'side'], covers: ['sidebar-side'] },
    { id: 'outline-placement', sectionId: 'layout', label: t('editor.editorSettingsDialog.si.outlinePlacement.label'), description: t('editor.editorSettingsDialog.si.outlinePlacement.desc'), keywords: ['inline', 'floating', 'pinned', 'overlay', 'docked'], covers: ['sidebar-mode'] },
    { id: 'preview-layout', sectionId: 'layout', label: t('editor.editorSettingsDialog.si.previewLayout.label'), description: t('editor.editorSettingsDialog.si.previewLayout.desc'), keywords: ['split', 'tab'], covers: ['preview-layout'] },
    { id: 'split-lock', sectionId: 'layout', label: t('editor.editorSettingsDialog.si.splitLock.label'), description: t('editor.editorSettingsDialog.si.splitLock.desc'), typeChip: chipFor('split-locked'), covers: ['split-locked'] },
    { id: 'split-ratio', sectionId: 'layout', label: t('editor.editorSettingsDialog.si.splitRatio.label'), description: t('editor.editorSettingsDialog.si.splitRatio.desc'), typeChip: chipFor('split-ratio', { min: 15, max: 85, unit: '%' }), covers: ['split-ratio'] },

    // ── Editor ──────────────────────────────────────────────────────────
    { id: 'word-wrap', sectionId: 'editor', label: t('editor.editorSettingsDialog.si.wordWrap.label'), description: t('editor.editorSettingsDialog.si.wordWrap.desc'), typeChip: chipFor('word-wrap'), covers: ['word-wrap'] },
    { id: 'line-numbers', sectionId: 'editor', label: t('editor.editorSettingsDialog.si.lineNumbers.label'), description: t('editor.editorSettingsDialog.si.lineNumbers.desc'), keywords: ['gutter'], typeChip: chipFor('line-numbers'), covers: ['line-numbers'] },
    { id: 'tab-size', sectionId: 'editor', label: t('editor.editorSettingsDialog.si.tabSize.label'), description: t('editor.editorSettingsDialog.si.tabSize.desc'), keywords: ['indent', '2', '4', '8'], typeChip: chipFor('tab-size'), covers: ['tab-size'] },
    { id: 'show-whitespace', sectionId: 'editor', label: t('editor.editorSettingsDialog.si.showWhitespace.label'), description: t('editor.editorSettingsDialog.si.showWhitespace.desc'), keywords: ['invisible', 'characters', 'dots'], typeChip: chipFor('show-whitespace'), covers: ['show-whitespace'] },
    { id: 'vim-mode', sectionId: 'editor', label: t('editor.editorSettingsDialog.si.vimMode.label'), description: t('editor.editorSettingsDialog.si.vimMode.desc'), keywords: ['modal', 'keymap'], typeChip: chipFor('vim-mode'), covers: ['vim-mode'] },
    { id: 'spell-check', sectionId: 'editor', label: t('editor.editorSettingsDialog.si.spellCheck.label'), description: t('editor.editorSettingsDialog.si.spellCheck.desc'), keywords: ['spelling', 'typos'], typeChip: chipFor('spell-check'), covers: ['spell-check'] },
    { id: 'autosave-interval', sectionId: 'editor', label: t('editor.editorSettingsDialog.si.autosaveInterval.label'), description: t('editor.editorSettingsDialog.si.autosaveInterval.desc'), keywords: ['save', 'debounce', 'timer'], typeChip: chipFor('autosave-interval', { min: 500, max: 5000, unit: 'ms' }), covers: ['autosave-interval'] },
    { id: 'font-size', sectionId: 'editor', label: t('editor.editorSettingsDialog.si.fontSize.label'), description: t('editor.editorSettingsDialog.si.fontSize.desc'), typeChip: chipFor('font-size', { min: 10, max: 24, unit: 'px' }), covers: ['font-size'] },

    // ── Appearance ──────────────────────────────────────────────────────
    { id: 'theme-mode', sectionId: 'appearance', label: t('editor.editorSettingsDialog.si.themeMode.label'), description: t('editor.editorSettingsDialog.si.themeMode.desc'), keywords: ['dark', 'light', 'auto', 'color scheme'], covers: ['admin-theme-mode'] },
    { id: 'seed', sectionId: 'appearance', label: t('editor.editorSettingsDialog.si.seed.label'), description: t('editor.editorSettingsDialog.si.seed.desc'), keywords: ['color', 'picker', 'accent', 'palette'], covers: ['admin-theme-seed'] },
    { id: 'bg-preset', sectionId: 'appearance', label: t('editor.editorSettingsDialog.si.bgPreset.label'), description: t('editor.editorSettingsDialog.si.bgPreset.desc'), keywords: ['paper', 'slate', 'white', 'sepia', 'background'], covers: ['admin-bg-preset'] },
    { id: 'font-display', sectionId: 'appearance', label: t('editor.editorSettingsDialog.si.fontDisplay.label'), description: t('editor.editorSettingsDialog.si.fontDisplay.desc'), keywords: ['serif', 'sans', 'typography', 'font'], covers: ['admin-font-display'] },
    { id: 'rail-style', sectionId: 'appearance', label: t('editor.editorSettingsDialog.si.railStyle.label'), description: t('editor.editorSettingsDialog.si.railStyle.desc'), keywords: ['sidebar', 'rail'], covers: ['admin-rail-style'] },
    { id: 'editor-theme', sectionId: 'appearance', label: t('editor.editorSettingsDialog.si.editorTheme.label'), description: t('editor.editorSettingsDialog.si.editorTheme.desc'), keywords: ['codemirror', 'cm6'], covers: ['editor-theme-override'] },
    // Lives on ProfilePage.vue today, not EditorSettingsDialog — the old
    // dialog's settingsIndex predates this manifest key and never covered
    // it. Grouped under Appearance (matches the manifest's own `section`)
    // since it's a display/UI preference like its neighbors. Carries
    // `route: '/profile'` since its control isn't in this shell's DOM at
    // all, so the jump handler navigates there instead of scrolling.
    { id: 'editor-fab-visible', sectionId: 'appearance', label: t('settings.searchIndex.editorFabVisible.label'), description: t('settings.searchIndex.editorFabVisible.description'), keywords: ['floating action button', 'new post', 'profile'], typeChip: chipFor('editor_fab_visible'), route: '/profile', covers: ['editor_fab_visible'] },

    // ── Accessibility ───────────────────────────────────────────────────
    { id: 'contrast', sectionId: 'accessibility', label: t('editor.editorSettingsDialog.si.contrast.label'), description: t('editor.editorSettingsDialog.si.contrast.desc'), keywords: ['wcag', 'aaa', 'accessibility', 'contrast'], covers: ['admin-contrast'] },
    { id: 'focus-ring', sectionId: 'accessibility', label: t('editor.editorSettingsDialog.si.focusRing.label'), description: t('editor.editorSettingsDialog.si.focusRing.desc'), keywords: ['keyboard', 'outline', 'focus'], covers: ['admin-focus-ring'] },
    { id: 'reduce-motion', sectionId: 'accessibility', label: t('editor.editorSettingsDialog.si.reduceMotion.label'), description: t('editor.editorSettingsDialog.si.reduceMotion.desc'), keywords: ['animation', 'transition', 'motion'], covers: ['admin-reduce-motion'] },
    { id: 'tab-moves-focus', sectionId: 'accessibility', label: t('editor.editorSettingsDialog.si.tabMovesFocus.label'), description: t('editor.editorSettingsDialog.si.tabMovesFocus.desc'), keywords: ['keyboard', 'tab'], typeChip: chipFor('tab-moves-focus'), covers: ['tab-moves-focus'] },
  ]
}

/** Builds the user-scope search index for the editor settings surface. */
export function buildEditorIndex(t: Translate): SettingsIndexEntry[] {
  const sectionLabels: Record<string, string> = {
    layout: t('editor.editorSettingsDialog.catLayout'),
    editor: t('editor.editorSettingsDialog.catEditor'),
    appearance: t('editor.editorSettingsDialog.catAppearance'),
    accessibility: t('editor.editorSettingsDialog.catAccessibility'),
  }
  return editorEntries(t).map(entry => ({
    ...entry,
    sectionLabel: sectionLabels[entry.sectionId] ?? entry.sectionId,
  }))
}
