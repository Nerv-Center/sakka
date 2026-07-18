import { describe, it, expect } from 'vitest'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { SETTINGS_MANIFEST } from '@/api/generated/settings-manifest'
import { buildInstanceIndex, buildEditorIndex, typeChipFor } from './search-index'

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })
const t = i18n.global.t

// The section-id sets a settings hub / editor settings shell is allowed to
// navigate to (SettingsShell rail items). Hub: general/content/branding/git/
// media/integrations/security/bot-protection — note "branding" and
// "bot-protection" aren't registered in pages/settings/sections.ts yet (that
// wiring is a later task), but the manifest keys they'll host already exist
// and must already be findable.
const HUB_SECTION_IDS = new Set([
  'general', 'content', 'branding', 'git', 'media', 'integrations', 'security', 'bot-protection',
])
const EDITOR_SECTION_IDS = new Set(['layout', 'editor', 'appearance', 'accessibility'])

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
    expect(siteTitle?.label).toBe('Site Title')
    expect(siteTitle?.label).not.toMatch(/^settings\./)

    const macConfig = index.find(e => e.covers.includes('security.mac_config'))
    expect(macConfig?.label).toBe('Access Control Policies')
  })

  it('always supplies a human-readable sectionLabel', () => {
    for (const entry of index) {
      expect(entry.sectionLabel, `entry "${entry.id}" is missing sectionLabel`).toBeTruthy()
      expect(entry.sectionLabel, `entry "${entry.id}" sectionLabel looks like a raw key`).not.toMatch(/^settings\./)
    }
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

  it('has unique entry ids', () => {
    const ids = index.map(e => e.id)
    expect(new Set(ids).size).toBe(ids.length)
  })

  it('every sectionId is a known editor section', () => {
    for (const entry of index) {
      expect(EDITOR_SECTION_IDS.has(entry.sectionId), `entry "${entry.id}" has unknown sectionId "${entry.sectionId}"`).toBe(true)
    }
  })

  // The parity gate that motivated this task: EditorSettingsDialog's old
  // hand-rolled settingsIndex (23 entries) predates `editor_fab_visible`
  // (a ProfilePage.vue preference added to the manifest afterwards) and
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
