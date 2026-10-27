import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { flushPromises, mount, RouterLinkStub } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import DestinationField from './DestinationField.vue'
import { getDestinationSections, searchDestinations } from '@/api/space-navigation'
vi.mock('@/api/space-navigation', () => ({ getDestinationSections: vi.fn(), searchDestinations: vi.fn() }))
beforeEach(() => { vi.spyOn(console, 'warn') })
afterEach(() => {
  try {
    expect(vi.mocked(console.warn).mock.calls.filter(([message]) => /Failed to resolve component: router-?link/i.test(String(message)))).toEqual([])
  } finally { vi.restoreAllMocks() }
})

it('shows the rendered section anchor supplied by the server', async () => {
  const target = { kind: 'page' as const, key: 'page-key', scope: { kind: 'this_space' as const } }
  vi.mocked(searchDestinations).mockResolvedValue({ items: [{ target, title: 'Characters', published: true, public_url: '/blogs/game/cast/' }], next_cursor: null })
  vi.mocked(getDestinationSections).mockResolvedValue([{ id: 'cast', name: 'The cast', fragment: 'owned-page-key-section-cast' }])
  const wrapper = mount(DestinationField, { props: { space: 'game', modelValue: { target, section_id: 'cast' } }, global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { RouterLink: RouterLinkStub } } })
  try {
    await flushPromises()
    expect(wrapper.get('dd').text()).toBe('/blogs/game/cast/#owned-page-key-section-cast')
  } finally { wrapper.unmount() }
})
