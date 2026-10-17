import { afterEach, describe, expect, it, vi } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import FixturePreview from './FixturePreview.vue'
import SectionsEditor from '@/kanri/panels/SectionsEditor.vue'

vi.mock('@/api/client', () => ({
  heroPreview: vi.fn().mockRejectedValue(new Error('offline')),
  renderHomePreview: vi.fn().mockRejectedValue(new Error('offline')),
}))
const global = { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] }
afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals(); vi.restoreAllMocks() })

describe('preview host recovery', () => {
  it('bounds optional home-fixture preparation and aborts it before Retry', async () => {
    vi.useFakeTimers()
    const fetch = vi.fn().mockImplementation(() => new Promise<Response>(() => {}))
    vi.stubGlobal('fetch', fetch)
    const w = mount(FixturePreview, { props: { theme: 'vanilla-base', tab: 'home' }, global })
    try {
      await vi.advanceTimersByTimeAsync(15000)
      expect(w.get('[role="alert"]').text()).toContain('Preview unavailable')
      const options = fetch.mock.calls[0]?.[1] as RequestInit
      expect(options.signal?.aborted).toBe(true)
      await w.get('button.preview-retry').trigger('click')
      expect(fetch).toHaveBeenCalledTimes(2)
    } finally { w.unmount() }
  })

  it('shows an initial error and does not emit loaded for a failed fixture', async () => {
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new Error('offline')))
    const w = mount(FixturePreview, { props: { theme: 'vanilla-base' }, global })
    try {
      await flushPromises()
      expect(w.get('[role="alert"]').text()).toContain('Preview unavailable')
      expect(w.emitted('loaded')).toBeUndefined()
      expect(w.findAll('iframe').every(f => f.attributes('sandbox') === 'allow-scripts')).toBe(true)
      await w.get('button.preview-retry').trigger('click')
      await flushPromises()
      expect(w.get('[role="alert"]').text()).toContain('Preview unavailable')
    } finally { w.unmount() }
  })

  it.each(['home', 'space'])('catches %s preparation failures inside the recovery boundary', async kind => {
    const w = mount(SectionsEditor, {
      props: {
        scope: kind === 'home' ? null : { slug: 'example', name: 'Example', space_type: 'blog', visibility: 'public', category_count: 0 },
        modelValue: [{ type: 'hero' }], sectionTypes: [], theme: 'vanilla-base', brand: 'Example',
        homeChrome: { nav_links: [], header: {}, footer: { text: '' } },
      }, global,
    })
    try {
      await new Promise(resolve => setTimeout(resolve, 10)); await flushPromises()
      expect(w.get('[role="alert"]').text()).toContain('Preview unavailable')
      await w.get('button.preview-retry').trigger('click'); await flushPromises()
      expect(w.get('[role="alert"]').text()).toContain('Preview unavailable')
    } finally { w.unmount() }
  })
})
