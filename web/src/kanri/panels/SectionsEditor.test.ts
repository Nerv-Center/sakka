import { describe, it, expect } from 'vitest'
import { createI18n } from 'vue-i18n'
import { mount, config } from '@vue/test-utils'
import en from '@/i18n/locales/en.json'
import SectionsEditor from './SectionsEditor.vue'
import FieldRenderer from '@/components/FieldRenderer.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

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

  it('coerces number field: string "7" → Number(7), empty string → key deleted', async () => {
    const numberField = { name: 'count', label: 'Count', field_type: 'number' }
    const w = mountEditor({
      modelValue: [{ type: 'posts' }],
      sectionTypes: [
        { name: 'posts', label: 'Posts', fields: [numberField] },
      ],
    })
    const fr = w.findComponent(FieldRenderer)
    // Emit raw string '7' — SectionsEditor must coerce to Number 7.
    await fr.vm.$emit('update', '7')
    let emitted = w.emitted('update:modelValue')!
    let sections = emitted.at(-1)![0] as Record<string, unknown>[]
    expect(sections[0]!['count']).toBe(7)
    expect(typeof sections[0]!['count']).toBe('number')
    // Emit empty string — key should be deleted (absent = engine default).
    await fr.vm.$emit('update', '')
    emitted = w.emitted('update:modelValue')!
    sections = emitted.at(-1)![0] as Record<string, unknown>[]
    expect(Object.prototype.hasOwnProperty.call(sections[0], 'count')).toBe(false)
  })

  it('coerces slugs field: newline-separated string → array of strings', async () => {
    const slugsField = { name: 'slugs', label: 'Slugs', field_type: 'slugs' }
    const w = mountEditor({
      modelValue: [{ type: 'hero' }],
      sectionTypes: [
        { name: 'hero', label: 'Hero', fields: [slugsField] },
      ],
    })
    const fr = w.findComponent(FieldRenderer)
    await fr.vm.$emit('update', 'a\nb')
    const emitted = w.emitted('update:modelValue')!
    const sections = emitted.at(-1)![0] as Record<string, unknown>[]
    expect(sections[0]!['slugs']).toEqual(['a', 'b'])
  })
})
