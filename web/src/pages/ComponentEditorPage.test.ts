import { describe, it, expect, vi } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { defineComponent } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
vi.mock('vue-router', () => ({ useRoute: () => ({ params: { name: 'spoiler', slug: 'vanilla-base' } }) }))
vi.mock('@/api/client', () => ({ getComponentConfig: vi.fn(), updateComponentConfig: vi.fn() }))
import { getComponentConfig } from '@/api/client'
import ComponentEditorPage from './ComponentEditorPage.vue'

const Editor = defineComponent({ template: '<div><slot name="config"/></div>' })

// The inheritance chips are Badges, which carry their dark and high contrast colours.
describe('ComponentEditorPage inheritance chips', () => {
  it('draws an inherited value as the emerald Badge and an override as the amber one', async () => {
    vi.mocked(getComponentConfig).mockResolvedValue({
      values: { style: 'blur', label: 'Show' },
      sources: { style: 'theme', label: 'instance' },
      inherited: { style: 'blur', label: 'Reveal' },
    })
    const w = mount(ComponentEditorPage, {
      global: {
        plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
        stubs: { UiEditor: Editor, EditorToolbarNav: true, SpoilerConfig: true, CardStyleLibrary: true },
      },
    })
    await flushPromises()
    const rows = w.findAll('.cascade-row')
    const chip = (key: string) => rows.find(row => row.text().startsWith(key))!.find('[class*="badge--"]')
    expect(chip('style').classes()).toContain('badge--emerald')
    expect(chip('label').classes()).toContain('badge--amber')
    w.unmount()
  })

  it.each([
    ['style', 'label', 'color'],
    ['label', 'color', 'style'],
  ])('keeps the same order when the reply starts with %s', async (...keys) => {
    const values = { style: 'blur', label: 'Show', color: 'red' }
    vi.mocked(getComponentConfig).mockResolvedValue({
      values,
      sources: Object.fromEntries(keys.map(key => [key, 'theme' as const])),
      inherited: values,
    })
    const wrapper = mount(ComponentEditorPage, {
      global: {
        plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
        stubs: { UiEditor: Editor, EditorToolbarNav: true, SpoilerConfig: true, CardStyleLibrary: true },
      },
    })
    await flushPromises()
    expect(wrapper.findAll('.cascade-key').map(el => el.text())).toEqual(['color', 'label', 'style'])
    expect(wrapper.findAll('.cascade-val').map(el => el.text())).toEqual(['red', 'Show', 'blur'])
    wrapper.unmount()
  })
})
