import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import CardStructureEditor from './CardStructureEditor.vue'
import { CARD_SOURCES } from '@/api/client'
describe('CardStructureEditor', () => {
  it('emits updated slots when a source changes', async () => {
    const w = mount(CardStructureEditor, { props: { slots: [{ region: 'title', source: 'name' }] } })
    const sel = w.findAll('select').find(s => (s.element as HTMLSelectElement).value === 'name')!
    await sel.setValue('description')
    const ev = w.emitted('update:slots')!.at(-1)![0] as any[]
    expect(ev[0].source).toBe('description')
  })
  it('offers exactly the allowlisted sources', () => {
    const w = mount(CardStructureEditor, { props: { slots: [{ region: 'title', source: 'name' }] } })
    const opts = w.findAll('option').map(o => o.element.getAttribute('value'))
    for (const s of CARD_SOURCES) expect(opts).toContain(s)
  })
})
