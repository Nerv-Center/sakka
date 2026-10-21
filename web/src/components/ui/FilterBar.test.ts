import { afterEach, describe, expect, it, vi } from 'vitest'
import { mount, enableAutoUnmount, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import FilterBar from './FilterBar.vue'
import FilterSheet from './FilterSheet.vue'
enableAutoUnmount(afterEach)
afterEach(() => vi.restoreAllMocks())
const global = { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { FilterSheet: true } }
describe('FilterBar', () => {
  it('keeps viewport-based mobile filters unless a panel supplies its width mode', async () => {
    vi.spyOn(window, 'matchMedia').mockReturnValue({ matches: true, addEventListener: vi.fn(), removeEventListener: vi.fn() } as unknown as MediaQueryList)
    const w = mount(FilterBar, { props: { search: '' }, slots: { filters: '<button>Status</button>' }, global })
    await flushPromises()
    expect(w.findComponent(FilterSheet).exists()).toBe(true)
    await w.setProps({ compact: false })
    expect(w.findComponent(FilterSheet).exists()).toBe(false)
    await w.setProps({ compact: true })
    expect(w.findComponent(FilterSheet).exists()).toBe(true)
  })
  it('gives typed search text the admin foreground color', () => {
    const w = mount(FilterBar, { props: { search: 'Hello' }, global })
    expect(w.get('input').classes()).toContain('text-admin-fg')
  })
  it('outlines the search field with the control border', () => {
    const w = mount(FilterBar, { props: { search: '' }, global })
    expect(w.get('input').classes()).toContain('ring-admin-control-border')
  })
})
