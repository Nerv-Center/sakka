import { describe, it, expect } from 'vitest'
import { mount, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import CardStructureEditor from './CardStructureEditor.vue'
import { CARD_REGIONS, CARD_SOURCES, POST_SOURCES, type CardSlot, type SectionSlot } from '@/api/client'
import { SOURCE_LABEL, sourceLabel, sourcesForRegion, SECTION_REGION_SOURCES } from './cardFriendly'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

// The structure editor is now a visual zone stack: each slot is a clickable
// zone card; selecting it reveals a row of plain-language source pills. We
// drive it by clicking the zone, then clicking a pill.

function mountWith(slots: CardSlot[], selected: number | null = null) {
  return mount(CardStructureEditor, { props: { slots, selected } })
}

describe('CardStructureEditor', () => {
  it('emits updated slots when a source pill is chosen', async () => {
    // A title zone selected so its pill row is visible. title's palette
    // includes "Latest post" (latest_title).
    const w = mountWith([{ region: 'title', source: 'name' }], 0)
    const pill = w.findAll('button.pill').find(b => b.text() === sourceLabel('latest_title'))!
    expect(pill).toBeTruthy()
    await pill.trigger('click')
    const ev = w.emitted('update:slots')!.at(-1)![0] as { source: string }[]
    expect(ev[0]!.source).toBe('latest_title')
  })

  it('offers the region-appropriate sources as plain-language pills', async () => {
    const w = mountWith([{ region: 'title', source: 'name' }], 0)
    const labels = w.findAll('button.pill').map(p => p.text())
    // Every pill maps to a real allowlisted source (presentation, not a new gate).
    for (const src of sourcesForRegion('title', 'name')) {
      expect(labels).toContain(sourceLabel(src))
    }
    // And the offered sources are a subset of the global allowlist.
    const allowedLabels = CARD_SOURCES.map(s => sourceLabel(s))
    for (const label of labels) expect(allowedLabels).toContain(label)
  })

  it('keeps every allowlisted source reachable across the region palettes', () => {
    // No source in the allowlist is orphaned: each appears in at least one
    // region's pill palette, and each has a friendly label.
    const reachable = new Set<string>()
    for (const region of CARD_REGIONS) {
      for (const src of sourcesForRegion(region, 'name')) reachable.add(src)
    }
    for (const src of CARD_SOURCES) {
      expect(SOURCE_LABEL[src]).toBeTruthy()
      expect(reachable.has(src)).toBe(true)
    }
  })

  it('renders one zone card per slot with its friendly region badge', () => {
    const w = mountWith([
      { region: 'eyebrow', source: 'card_label' },
      { region: 'body', source: 'visual' },
      { region: 'title', source: 'name' },
    ])
    const zones = w.findAll('[data-testid="card-slot"]')
    expect(zones).toHaveLength(3)
    // The cover zone shows its plain-language source name, not the enum.
    expect(zones[1]!.text()).toContain('Space image')
    expect(zones[1]!.text()).not.toContain('visual')
  })

  it('emits a selection when a zone is clicked', async () => {
    const w = mountWith([{ region: 'title', source: 'name' }], null)
    await w.find('[data-testid="card-slot"]').trigger('click')
    expect(w.emitted('update:selected')!.at(-1)![0]).toBe(0)
  })

  // ── Keyboard-accessibility fixes ─────────────────────────────────────────

  it('zone element has role="button" and tabindex="0"', () => {
    const w = mountWith([{ region: 'title', source: 'name' }], null)
    const zone = w.find('[data-testid="card-slot"]')
    expect(zone.attributes('role')).toBe('button')
    expect(zone.attributes('tabindex')).toBe('0')
  })

  it('keydown Enter on a zone emits the same update:selected as a click', async () => {
    const w = mountWith([{ region: 'title', source: 'name' }], null)
    const zone = w.find('[data-testid="card-slot"]')
    await zone.trigger('keydown', { key: 'Enter' })
    expect(w.emitted('update:selected')!.at(-1)![0]).toBe(0)
  })

  it('keydown Space on a zone emits update:selected', async () => {
    const w = mountWith([{ region: 'title', source: 'name' }], null)
    const zone = w.find('[data-testid="card-slot"]')
    await zone.trigger('keydown', { key: ' ' })
    expect(w.emitted('update:selected')!.at(-1)![0]).toBe(0)
  })

  it('add-zone palette closes on Escape', async () => {
    const w = mountWith([])
    // Open the palette by clicking the trigger.
    await w.find('button.zone-add').trigger('click')
    expect(w.find('.add-palette').exists()).toBe(true)
    // Press Escape inside the wrapper to close it.
    await w.find('.relative').trigger('keydown', { key: 'Escape' })
    expect(w.find('.add-palette').exists()).toBe(false)
  })

  // ── Parameterized `sources` prop: section authoring (POST_SOURCES) ──────────
  //
  // The same component edits a section's per-item zones when handed POST_SOURCES.
  // It then offers POST fields (title, summary, …) — never the space fields the
  // card default offers — and seeds a new zone from the section region palette.

  function mountSection(slots: SectionSlot[], selected: number | null = null) {
    return mount(CardStructureEditor, { props: { slots, selected, sources: POST_SOURCES } })
  }

  it('offers POST sources (not space fields) when handed POST_SOURCES', () => {
    // A title zone selected so its pill row is visible.
    const w = mountSection([{ region: 'title', source: 'title' }], 0)
    const labels = w.findAll('button.pill').map(p => p.text())
    // The offered pills map to POST sources via the section region palette.
    for (const src of SECTION_REGION_SOURCES.title) {
      expect(labels).toContain(sourceLabel(src))
    }
    // And NONE of them is a card-only space field that isn't also a post source
    // (e.g. 'visual'/'post_count' must not leak into a section's title palette).
    const postLabels = POST_SOURCES.map(s => sourceLabel(s))
    for (const label of labels) expect(postLabels).toContain(label)
  })

  it('keeps every POST source reachable across the section region palettes', () => {
    const reachable = new Set<string>()
    for (const region of CARD_REGIONS) {
      for (const src of SECTION_REGION_SOURCES[region]) reachable.add(src)
    }
    for (const src of POST_SOURCES) {
      expect(SOURCE_LABEL[src]).toBeTruthy()
      expect(reachable.has(src)).toBe(true)
    }
  })

  it('seeds a new section zone with a POST source (from the section palette)', async () => {
    const w = mountSection([])
    await w.find('button.zone-add').trigger('click')
    // Add a "body" (Cover) zone — its section default is `cover` (a post field).
    const opt = w.findAll('button.add-opt').find(b => b.text().includes('Cover'))!
    expect(opt).toBeTruthy()
    await opt.trigger('click')
    const emitted = w.emitted('update:slots')!.at(-1)![0] as SectionSlot[]
    expect(emitted).toHaveLength(1)
    expect(emitted[0]!.region).toBe('body')
    // The seeded source is a post field (the section palette's first body entry),
    // proving the parameterization drives zone seeding too.
    expect(POST_SOURCES).toContain(emitted[0]!.source)
    expect(emitted[0]!.source).toBe('cover')
  })

  it('card behavior is unchanged when no sources prop is given (default = CARD_SOURCES)', () => {
    // Title zone with the card default: its palette is the CARD region map, and
    // every offered pill is a space field — proving the default path is intact.
    const w = mountWith([{ region: 'title', source: 'name' }], 0)
    const labels = w.findAll('button.pill').map(p => p.text())
    for (const src of sourcesForRegion('title', 'name')) {
      expect(labels).toContain(sourceLabel(src))
    }
    const cardLabels = CARD_SOURCES.map(s => sourceLabel(s))
    for (const label of labels) expect(cardLabels).toContain(label)
  })
})
