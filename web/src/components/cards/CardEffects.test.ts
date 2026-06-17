import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import CardEffects from './CardEffects.vue'
import type { CardSlot } from '@/api/client'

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
})
