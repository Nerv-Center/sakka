import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import SectionsEditor from './SectionsEditor.vue'

const SPACE_TYPES = [
  { name: 'posts', label: 'Posts', fields: [{ name: 'section_style', label: 'Style', field_type: 'section_style' }] },
  { name: 'hero', label: 'Hero', fields: [{ name: 'source', label: 'Content', field_type: 'select', options: ['recent', 'picked'] }] },
]

function mountEditor(extra = {}) {
  return mount(SectionsEditor, {
    props: {
      scope: { slug: 'x', name: 'X', space_type: 'blog' } as never,
      modelValue: [{ type: 'posts', section_style: 'grid' }],
      sectionTypes: SPACE_TYPES, theme: 'vanilla-base', brand: 'X', ...extra,
    },
    global: { stubs: { teleport: true } },
  })
}

describe('SectionsEditor', () => {
  it('renders a row per section with an add chip per type', () => {
    const w = mountEditor()
    expect(w.findAll('[data-testid="portal-section-row"]')).toHaveLength(1)
    expect(w.find('[data-testid="portal-add-hero"]').exists()).toBe(true)
    expect(w.find('[data-testid="portal-add-posts"]').exists()).toBe(true)
  })
  it('add chip appends a section and emits update:modelValue', async () => {
    const w = mountEditor()
    await w.find('[data-testid="portal-add-hero"]').trigger('click')
    const emitted = w.emitted('update:modelValue')
    expect(emitted).toBeTruthy()
    const last = emitted!.at(-1)![0] as unknown[]
    expect(last).toHaveLength(2)
    expect((last[1] as { type: string }).type).toBe('hero')
  })
  it('remove drops a section and emits', async () => {
    const w = mountEditor()
    await w.find('[title="Remove"]').trigger('click')
    expect((w.emitted('update:modelValue')!.at(-1)![0] as unknown[])).toHaveLength(0)
  })
})
