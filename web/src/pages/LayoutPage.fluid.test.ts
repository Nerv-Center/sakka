import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, flushPromises, config } from '@vue/test-utils'
import { defineComponent } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { LayoutState } from '@/api/client'
vi.mock('@/api/client', () => ({ getLayout: vi.fn(), updateLayout: vi.fn(), triggerBuild: vi.fn() }))
import { getLayout, updateLayout } from '@/api/client'
import LayoutPage from './LayoutPage.vue'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
const Editor = defineComponent({ template: '<div><slot name="config"/><button @click="$emit(\'save\')">Save test</button></div>' })
const state = () => {
  const values = { max_width: 56, post_width: 30, post_follows_page: false, grid_min_width: 16, grid_max_columns: 0, sticky_nav: false, toc: 'floating', show_tags: true, show_date: true, show_author: true }
  return { values, inherited: { ...values }, sources: Object.fromEntries(Object.keys(values).map(k => [k, 'builtin'])) } as LayoutState
}
async function setup() {
  vi.mocked(getLayout).mockResolvedValue(state())
  vi.mocked(updateLayout).mockResolvedValue(state())
  const wrapper = mount(LayoutPage, { attachTo: document.body, global: { stubs: { UiEditor: Editor, FixturePreview: true, EditorToolbarNav: true } } })
  await flushPromises()
  return wrapper
}
const button = (w: ReturnType<typeof mount>, text: string) => w.findAll('button').find(b => b.text() === text)!
describe('fluid layout controls', () => {
  beforeEach(() => vi.clearAllMocks())
  it('keeps an existing independent body width when linking and unlinking', async () => {
    const w = await setup()
    const linked = w.get('input[aria-label="Content follows page"]')
    await linked.setValue(true)
    expect(w.get('input[aria-label="Content width"][type="number"]').isVisible()).toBe(false)
    await w.get('input[aria-label="Page width"][type="number"]').setValue('72')
    await linked.setValue(false)
    expect((w.get('input[aria-label="Content width"][type="number"]').element as HTMLInputElement).value).toBe('30')
    w.unmount()
  })
  it('offers a column cap first and keeps advanced width behind Card width', async () => {
    const w = await setup()
    await button(w, 'Cards').trigger('click')
    expect(w.get('fieldset').text()).toContain('Maximum columns')
    expect(w.get('input[aria-label="Minimum card width"][type="number"]').isVisible()).toBe(false)
    await w.get('input[name="grid-max-columns"][value="3"]').setValue()
    await button(w, 'Save test').trigger('click')
    await flushPromises()
    expect(updateLayout).toHaveBeenCalledWith({ grid_max_columns: 3 })
    w.unmount()
  })
  it('does not change saved values when switching sections or opening Card width', async () => {
    const w = await setup()
    await button(w, 'Cards').trigger('click')
    await w.get('[data-testid="card-details"]').trigger('click')
    expect(w.get('input[aria-label="Minimum card width"][type="number"]').isVisible()).toBe(true)
    await button(w, 'Page').trigger('click')
    await button(w, 'Save test').trigger('click')
    expect(updateLayout).not.toHaveBeenCalled()
    w.unmount()
  })
})
