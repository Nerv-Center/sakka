import { describe, it, expect } from 'vitest'
import { mount, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import CardEffects from './CardEffects.vue'
import { POST_SOURCES, type CardSlot, type SectionSlot } from '@/api/client'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

const slots3: CardSlot[] = [
  { region: 'eyebrow', source: 'card_label' },
  { region: 'body', source: 'visual' },
  { region: 'title', source: 'name' },
]

describe('CardEffects', () => {
  it('renders one apply-to segment per zone (reuses SegmentedControl)', () => {
    const w = mount(CardEffects, { props: { slots: slots3 } })
    // SegmentedControl emits a role="radio" per option.
    expect(w.findAll('[role="radio"]')).toHaveLength(3)
  })

  it('resets the apply target when a zone is removed, so the effect lands on zone 0', async () => {
    const w = mount(CardEffects, { props: { slots: slots3 } })
    // Target the LAST zone (index 2) via the apply-to control.
    await w.findAll('[role="radio"]')[2]!.trigger('click')
    // Remove a zone: indices shift, so applyIndex must reset to 0 rather than
    // stay pointing at a now-different zone (the bug this guards).
    await w.setProps({ slots: slots3.slice(0, 2) })
    // Apply 'goo' — it must hit slot 0, not the stale index.
    const goo = w.findAll('button.fx').find(t => t.text().toLowerCase().includes('goo'))!
    await goo.trigger('click')
    const emitted = w.emitted('update:slots')!.at(-1)![0] as CardSlot[]
    expect(emitted[0]!.effect).toBe('goo')
    expect(emitted[1]!.effect).toBeUndefined()
  })

  it('clears a zone effect when None is chosen', async () => {
    const withEffect: CardSlot[] = [{ region: 'title', source: 'name', effect: 'goo' }]
    const w = mount(CardEffects, { props: { slots: withEffect } })
    const none = w.findAll('button.fx').find(t => t.text().toLowerCase().includes('none'))!
    await none.trigger('click')
    const emitted = w.emitted('update:slots')!.at(-1)![0] as CardSlot[]
    expect(emitted[0]!.effect).toBeUndefined()
  })

  // ── Parameterized for section authoring: SectionSlot[] + POST_SOURCES ───────
  //
  // The panel is generic over the slot type, so a section editor passing
  // SectionSlot[] (post-field sources) gets SectionSlot[] back. Effects are
  // source-agnostic, so the gallery is unchanged — `sources` is accepted only to
  // share one prop contract with the structure editor.

  it('applies an effect to a SectionSlot[] and emits the section slot type', async () => {
    const sectionSlots: SectionSlot[] = [
      { region: 'title', source: 'title' },
      { region: 'body', source: 'cover' },
    ]
    const w = mount(CardEffects, { props: { slots: sectionSlots, sources: POST_SOURCES } })
    // One apply-to segment per section zone — proves it rendered against sections.
    expect(w.findAll('[role="radio"]')).toHaveLength(2)
    const goo = w.findAll('button.fx').find(t => t.text().toLowerCase().includes('goo'))!
    await goo.trigger('click')
    const emitted = w.emitted('update:slots')!.at(-1)![0] as SectionSlot[]
    expect(emitted[0]!.effect).toBe('goo')
    // The post-field source is preserved untouched (only `effect` changed).
    expect(emitted[0]!.source).toBe('title')
    expect(emitted[1]!.source).toBe('cover')
  })
})
