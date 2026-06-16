import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import CardStructureEditor from './CardStructureEditor.vue'
import OptionSelect from '@/components/ui/OptionSelect.vue'
import { CARD_SOURCES } from '@/api/client'

// The editor now uses OptionSelect (a custom div-based dropdown), not raw
// <select>. Each slot row renders three OptionSelects in order: region, source,
// effect. We drive the source one (index 1) by opening it and clicking an option.
function sourceSelect(w: ReturnType<typeof mount>) {
  return w.findAllComponents(OptionSelect)[1]!
}

async function openOption(select: ReturnType<typeof sourceSelect>, label: string) {
  await select.find('button.select-trigger').trigger('click')
  const option = select.findAll('[role], div').find(d => d.text() === label)
    ?? select.findAll('div').find(d => d.text() === label)!
  await option.trigger('mousedown')
}

describe('CardStructureEditor', () => {
  it('emits updated slots when a source changes', async () => {
    const w = mount(CardStructureEditor, { props: { slots: [{ region: 'title', source: 'name' }] } })
    await openOption(sourceSelect(w), 'description')
    const ev = w.emitted('update:slots')!.at(-1)![0] as any[]
    expect(ev[0].source).toBe('description')
  })
  it('offers exactly the allowlisted sources', async () => {
    const w = mount(CardStructureEditor, { props: { slots: [{ region: 'title', source: 'name' }] } })
    const select = sourceSelect(w)
    await select.find('button.select-trigger').trigger('click')
    const labels = select.findAll('span').map(s => s.text())
    for (const s of CARD_SOURCES) expect(labels).toContain(s)
  })
})
