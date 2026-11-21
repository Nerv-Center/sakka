import { describe, it, expect } from 'vitest'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { SETTINGS_MANIFEST } from '@/api/generated/settings-manifest'
import { settingsSections } from '@/pages/settings/sections'
import { buildInstanceIndex, buildEditorIndex, typeChipFor } from './search-index'
import { entryMatches } from './search-entry'
import { USER_SETTINGS_SECTIONS } from './user-sections'

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })
const t = i18n.global.t

// The section ids each settings shell can navigate to (SettingsShell rail
// items), taken from the lists the shells render: sections.ts for the
// instance settings hub, user-sections.ts for the user's own settings page.
// Renaming or removing a section there breaks these tests instead of
// drifting silently.
const HUB_SECTION_IDS = new Set(settingsSections.map(s => s.id))
const EDITOR_SECTION_IDS = new Set<string>(USER_SETTINGS_SECTIONS.map(s => s.id))

describe('typeChipFor', () => {
  it('renders bool as "on / off"', () => {
    expect(typeChipFor({ kind: 'bool' })).toBe('on / off')
  })

  it('renders enum as "choice"', () => {
    expect(typeChipFor({ kind: 'enum', allowed: ['a', 'b'] })).toBe('choice')
  })

  it('omits the chip for str', () => {
    expect(typeChipFor({ kind: 'str' })).toBeUndefined()
  })

  it('omits the chip for json', () => {
    expect(typeChipFor({ kind: 'json' })).toBeUndefined()
  })

  it('renders a bounded uint without a curated range as "number"', () => {
    // The manifest's own max (255) is the Rust storage type's ceiling, not a
    // curated UI range — trusting it here would be misleading, so a numeric
    // kind with no explicit range falls back to the generic chip.
    expect(typeChipFor({ kind: 'uint', max: 255 })).toBe('number')
  })

  it('renders a curated uint range as "min–max unit"', () => {
    expect(typeChipFor({ kind: 'uint', max: 255 }, { min: 10, max: 24, unit: 'px' })).toBe('10–24 px')
  })

  it('renders a curated float range as "min–max unit"', () => {
    expect(typeChipFor({ kind: 'float', min: 0, max: 100 }, { min: 15, max: 85, unit: '%' })).toBe('15–85%')
  })

  it('omits the space before a percent unit but keeps it for word units', () => {
    expect(typeChipFor({ kind: 'uint' }, { min: 0, max: 100, unit: '%' })).toBe('0–100%')
    expect(typeChipFor({ kind: 'uint' }, { min: 500, max: 5000, unit: 'ms' })).toBe('500–5000 ms')
  })
})

describe('buildInstanceIndex', () => {
  const index = buildInstanceIndex(t)

  it('is non-empty', () => {
    expect(index.length).toBeGreaterThan(0)
  })

  it('resolves human-readable labels, not raw i18n keys', () => {
    const siteTitle = index.find(e => e.covers.includes('site.title'))
    expect(siteTitle?.label).toBe('Site title')
    expect(siteTitle?.label).not.toMatch(/^settings\./)

    const macConfig = index.find(e => e.covers.includes('security.mac_config'))
    expect(macConfig?.label).toBe('Sign-in policies')
  })

  it('always supplies a human-readable sectionLabel', () => {
    for (const entry of index) {
      expect(entry.sectionLabel, `entry "${entry.id}" is missing sectionLabel`).toBeTruthy()
      expect(entry.sectionLabel, `entry "${entry.id}" sectionLabel looks like a raw key`).not.toMatch(/^[\w-]+(\.[\w-]+)+$/)
    }
  })

  it('names each section in the active locale', () => {
    const { shell } = en.kanri
    const xx = { ...en, kanri: { ...en.kanri, shell: { ...shell, nav: { ...shell.nav, views: { ...shell.nav.views, general: 'xx General' } } } } }
    const i18n = createI18n({ legacy: false, locale: 'xx', messages: { en, xx } })
    expect(buildInstanceIndex(i18n.global.t).find(entry => entry.id === 'base_url')?.sectionLabel).toBe('xx General')
  })

  it('has unique entry ids', () => {
    const ids = index.map(e => e.id)
    expect(new Set(ids).size).toBe(ids.length)
  })

  it('every sectionId is a known hub section', () => {
    for (const entry of index) {
      expect(HUB_SECTION_IDS.has(entry.sectionId), `entry "${entry.id}" has unknown sectionId "${entry.sectionId}"`).toBe(true)
    }
  })

  it('derives typeChip from the manifest kind (bool fields show "on / off")', () => {
    const webp = index.find(e => e.covers.includes('media.convert.webp'))
    expect(webp?.typeChip).toBe('on / off')
  })

  it('omits typeChip for str/json-kind fields', () => {
    const baseUrl = index.find(e => e.covers.includes('base_url'))
    expect(baseUrl?.typeChip).toBeUndefined()
  })

  // The parity gate: every instance-scope manifest key that has a
  // legacy_field (i.e. is a real, persisted setting — not a placeholder)
  // must be covered by at least one entry. A manifest key added without a
  // matching index entry fails this test, which is the whole point — the
  // old hub had no mechanism to catch that at all.
  it('covers every instance-scope manifest key that has a legacy_field', () => {
    const covered = new Set(index.flatMap(e => e.covers))
    const required = SETTINGS_MANIFEST.filter(e => e.scope === 'instance' && e.legacy_field !== undefined)
    const missing = required.map(e => e.key).filter(key => !covered.has(key))
    expect(missing, `instance-scope keys missing from the search index: ${missing.join(', ')}`).toEqual([])
  })

  it('covers the secret integration keys, pointing at the Integrations section', () => {
    const covered = new Map(index.flatMap(e => e.covers.map(key => [key, e] as const)))
    for (const key of ['security.abuseipdb_key', 'security.crowdsec_key', 'security.getipintel_email']) {
      const entry = covered.get(key)
      expect(entry, `secret "${key}" is not covered by any entry`).toBeTruthy()
      expect(entry?.sectionId, `secret "${key}" should point at the integrations section`).toBe('integrations')
    }
  })
})

describe('buildEditorIndex', () => {
  const index = buildEditorIndex(t)

  it('is non-empty', () => {
    expect(index.length).toBeGreaterThan(0)
  })

  it('resolves human-readable labels, not raw i18n keys', () => {
    const fontSize = index.find(e => e.id === 'font-size')
    expect(fontSize?.label).toBeTruthy()
    expect(fontSize?.label).not.toMatch(/^editor\./)
    expect(fontSize?.typeChip).toBe('10–24 px')
  })

  it('always supplies a human-readable sectionLabel', () => {
    for (const entry of index) {
      expect(entry.sectionLabel, `entry "${entry.id}" is missing sectionLabel`).toBeTruthy()
      expect(entry.sectionLabel, `entry "${entry.id}" sectionLabel looks like a raw key`).not.toMatch(/^editor\./)
    }
  })

  it('labels every entry with the name of its section in the user settings list', () => {
    for (const entry of index) {
      const section = USER_SETTINGS_SECTIONS.find(s => s.id === entry.sectionId)
      expect(section, `entry "${entry.id}" has unknown sectionId "${entry.sectionId}"`).toBeDefined()
      expect(entry.sectionLabel, `entry "${entry.id}" sectionLabel`).toBe(t(section!.labelKey))
    }
  })

  it('labels the floating button setting Profile', () => {
    expect(index.find(e => e.id === 'editor_fab_visible')?.sectionLabel).toBe('Profile')
  })

  it('has unique entry ids', () => {
    const ids = index.map(e => e.id)
    expect(new Set(ids).size).toBe(ids.length)
  })

  it('every sectionId is a known editor section', () => {
    for (const entry of index) {
      expect(EDITOR_SECTION_IDS.has(entry.sectionId), `entry "${entry.id}" has unknown sectionId "${entry.sectionId}"`).toBe(true)
    }
  })

  // The parity gate this index exists for: EditorSettingsDialog's old
  // hand-rolled settingsIndex (23 entries) predates `editor_fab_visible`
  // (a ProfileSection.vue preference added to the manifest afterwards) and
  // never covered it. Any user-scope manifest key without an entry fails
  // this test — including future ones nobody remembers to add by hand.
  it('covers every user-scope manifest key', () => {
    const covered = new Set(index.flatMap(e => e.covers))
    const required = SETTINGS_MANIFEST.filter(e => e.scope === 'user')
    const missing = required.map(e => e.key).filter(key => !covered.has(key))
    expect(missing, `user-scope keys missing from the editor search index: ${missing.join(', ')}`).toEqual([])
  })

  it('covers editor_fab_visible even though the old dialog index never had it', () => {
    const covered = new Set(index.flatMap(e => e.covers))
    expect(covered.has('editor_fab_visible')).toBe(true)
  })
})

// The reverse of the two "covers every manifest key" gates above: those
// prove every manifest key has an entry, but not that every entry's
// covers[] key actually points at a real manifest key. Without this, a
// typo'd or stale covers[] key (e.g. left behind after a manifest key is
// renamed) would silently satisfy coverage for a key that no longer exists
// while the renamed key goes unindexed — the forward-only gates wouldn't
// catch that; only checking both directions closes the loop.
describe('search index / manifest key parity (bidirectional)', () => {
  it('every covers[] key exists in SETTINGS_MANIFEST', () => {
    // Widened to Set<string> explicitly: SETTINGS_MANIFEST is `as const`, so
    // `entry.key`'s inferred type is the union of every literal key string,
    // not `string` — without this annotation, Set.has() would reject a
    // plain `string` argument (a covers[] entry) since the union is
    // narrower. Mirrors search-index.ts's own `manifestByKey` annotation.
    const manifestKeys: Set<string> = new Set(SETTINGS_MANIFEST.map(e => e.key))
    const allEntries = [...buildInstanceIndex(t), ...buildEditorIndex(t)]
    const orphans = allEntries.flatMap(entry =>
      entry.covers
        .filter(key => !manifestKeys.has(key))
        .map(key => `"${key}" (entry "${entry.id}")`),
    )
    expect(orphans, `covers[] keys not found in SETTINGS_MANIFEST: ${orphans.join(', ')}`).toEqual([])
  })
})

describe('cross-route jump entries', () => {
  // These five entries' real controls live on other top-level routes, not
  // in this shell's own DOM — a same-page scroll-jump can never resolve
  // their `data-setting-id` because it doesn't exist in this shell at all.
  // security.ip_reputation_enabled lives on FirewallPage.vue's Dashboard
  // tab ('/admin/firewall'); ip_reputation_threshold/block_tor/block_vpn
  // live on its Automated tab ('/admin/firewall/automated') — both verified
  // against router/index.ts's static /admin/firewall route entries and
  // atoms.ts's 'firewall' nav entry, category 'configure'). `route` tells
  // the jump handler to navigate to the page instead of scrolling.
  // editor_fab_visible has no route: its control is in the user settings
  // page's own Profile section.
  const EXPECTED_ROUTES: Record<string, string> = {
    'ip-reputation-enabled': '/admin/firewall',
    'ip-reputation-threshold': '/admin/firewall/automated',
    'block-tor': '/admin/firewall/automated',
    'block-vpn': '/admin/firewall/automated',
    'geoip-countries': '/admin/firewall/automated',
  }

  it('cross-shell entries point to the page that owns each control', () => {
    const allEntries = [...buildInstanceIndex(t), ...buildEditorIndex(t)]
    const allIds = new Set(allEntries.map(e => e.id))
    for (const id of Object.keys(EXPECTED_ROUTES)) {
      expect(allIds.has(id), `expected cross-route id "${id}" not found in either index`).toBe(true)
    }
    for (const entry of allEntries) {
      const expected = EXPECTED_ROUTES[entry.id]
      if (expected) {
        expect(entry.route, `entry "${entry.id}" should carry its cross-route jump target`).toBe(expected)
      } else {
        expect(entry.route, `entry "${entry.id}" has a route but its control lives inside this shell`).toBeUndefined()
      }
    }
  })
})

// Rows lost their description line, which search used to match against.
// Each pair is a word from the removed text and the entry that must still
// come up for it.
describe('search terms from removed descriptions', () => {
  const instance = buildInstanceIndex(t)
  const editor = buildEditorIndex(t)

  it.each([
    ['sitemaps', 'base_url'],
    ['search previews', 'site.description'],
    ['dates', 'site.locale'],
    ['dates', 'site.date_format'],
    ['invitation links', 'invite_ttl_hours'],
    ['wikis', 'site.default_theme'],
    ['separate', 'site.homepage_theme'],
    ['copyright', 'site.default_license'],
    ['new posts', 'site.default_visibility'],
    ['below', 'site.show_license_footer'],
    ['icon', 'site.show_license_badge'],
    ['toolbar', 'site.admin_bar_style'],
    ['space links', 'nav-links'],
    ['snapshot', 'git.enabled'],
    ['repos', 'git-remotes'],
    ['uploaded images', 'media.convert.webp'],
    ['uploaded images', 'media.convert.jxl'],
    ['poster', 'media.convert.video_thumbnails'],
    ['loudness', 'media.convert.video.normalize'],
    ['playback', 'media.convert.video.optimize'],
    ['reputation', 'abuseipdb'],
    ['threat intelligence', 'crowdsec'],
    ['geolocation', 'geoip.mmdb_path'],
    ['free', 'getipintel'],
    ['checks per day', 'security.abuseipdb_daily_quota'],
    ['checks per minute', 'security.getipintel_minute_quota'],
    ['visitors', 'geoip-countries'],
    ['scraper', 'bot-protection-flags'],
    ['watermark', 'bot-protection-honeypot'],
  ])('finds "%s" on %s', (query, id) => {
    const entry = instance.find(e => e.id === id)
    expect(entry, `no entry "${id}"`).toBeTruthy()
    expect(entryMatches(entry!, query)).toBe(true)
  })

  it('finds the editor button setting by "floating button"', () => {
    const entry = editor.find(e => e.id === 'editor_fab_visible')
    expect(entryMatches(entry!, 'floating button')).toBe(true)
  })

  it('never shows a raw key as a description', () => {
    for (const entry of [...instance, ...editor]) {
      expect(entry.description ?? '', `entry "${entry.id}" description looks like a raw key`).not.toMatch(/^[\w-]+(\.[\w-]+){2,}$/)
    }
  })
})
