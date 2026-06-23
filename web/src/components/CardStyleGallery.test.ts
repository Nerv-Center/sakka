import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { nextTick } from 'vue'
import { mount, flushPromises, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

vi.mock('@/api/client', () => ({
  getCardStyles: vi.fn().mockResolvedValue([
    { key: 'dominant', has_body: true },
    { key: 'glass', has_body: true },
    { key: 'minimal', has_body: false },
  ]),
  getComponentConfig: vi.fn().mockResolvedValue({
    values: { image_style: 'dominant' }, sources: {}, inherited: {},
  }),
  // useAdminTheme (imported by the gallery for preview mode) writes prefs
  // through on change — no-op them so its debounce can't throw in tests.
  getUserPreferences: vi.fn().mockResolvedValue({ preferences: {} }),
  updateUserPreferences: vi.fn().mockResolvedValue({}),
}))

import CardStyleGallery from './CardStyleGallery.vue'
import { useAdminTheme } from '@/composables/useAdminTheme'

describe('CardStyleGallery', () => {
  it('renders a tile per catalog style and badges + selects the theme default', async () => {
    const wrapper = mount(CardStyleGallery, { props: { modelValue: '', theme: 'vanilla-base' } })
    await flushPromises()

    expect(wrapper.findAll('.csg-tile')).toHaveLength(3)
    // The default (dominant) is badged, and with no override it is selected.
    const dominant = wrapper.find('[data-style="dominant"]')
    expect(dominant.find('.csg-badge').exists()).toBe(true)
    expect(dominant.classes()).toContain('is-selected')
  })

  it('picking a non-default style emits it; picking the default clears the override', async () => {
    const wrapper = mount(CardStyleGallery, { props: { modelValue: '', theme: 'vanilla-base' } })
    await flushPromises()

    await wrapper.find('[data-style="glass"]').trigger('click')
    expect(wrapper.emitted('update:modelValue')?.[0]).toEqual(['glass'])

    // Picking the theme default means "inherit" → emits ''.
    await wrapper.find('[data-style="dominant"]').trigger('click')
    expect(wrapper.emitted('update:modelValue')?.[1]).toEqual([''])
  })

  it('shows a reset only when overridden, and reset emits empty', async () => {
    const wrapper = mount(CardStyleGallery, { props: { modelValue: 'glass', theme: 'vanilla-base' } })
    await flushPromises()

    const reset = wrapper.find('[data-testid="card-style-reset"]')
    expect(reset.exists()).toBe(true)
    // glass (the override) is the selected tile, not the default.
    expect(wrapper.find('[data-style="glass"]').classes()).toContain('is-selected')

    await reset.trigger('click')
    expect(wrapper.emitted('update:modelValue')?.[0]).toEqual([''])
  })
})

describe('CardStyleGallery preview mode follows admin light/dark', () => {
  beforeEach(() => { useAdminTheme().setMode('dark') })
  afterEach(() => { useAdminTheme().setMode('auto') })

  // jsdom gives iframes a null contentDocument, so install a real one we can
  // inspect — the component sets data-theme on iframe.contentDocument.documentElement.
  function stubFrameDoc(frame: HTMLIFrameElement): Document {
    const doc = document.implementation.createHTMLDocument('')
    Object.defineProperty(frame, 'contentDocument', { configurable: true, value: doc })
    return doc
  }

  it('renders the preview iframes in the admin dark mode on load', async () => {
    const wrapper = mount(CardStyleGallery, { props: { modelValue: '', theme: 'vanilla-base' } })
    await flushPromises()
    const frame = wrapper.find('iframe.csg-preview')
    expect(frame.exists()).toBe(true)
    const doc = stubFrameDoc(frame.element as HTMLIFrameElement)
    await frame.trigger('load')
    expect(doc.documentElement.getAttribute('data-theme')).toBe('dark')
    wrapper.unmount()
  })

  it('re-applies the mode to loaded previews when the admin flips light/dark', async () => {
    const wrapper = mount(CardStyleGallery, { props: { modelValue: '', theme: 'vanilla-base' } })
    await flushPromises()
    const frame = wrapper.find('iframe.csg-preview')
    const doc = stubFrameDoc(frame.element as HTMLIFrameElement)
    await frame.trigger('load')
    expect(doc.documentElement.getAttribute('data-theme')).toBe('dark')

    useAdminTheme().setMode('light')
    await nextTick()
    expect(doc.documentElement.getAttribute('data-theme')).toBe('light')
    wrapper.unmount()
  })

  it('scales an over-tall card so the whole card fits the frame (no clip)', async () => {
    const wrapper = mount(CardStyleGallery, { props: { modelValue: '', theme: 'vanilla-base' } })
    await flushPromises()
    const frame = wrapper.find('iframe.csg-preview')
    const doc = stubFrameDoc(frame.element as HTMLIFrameElement)
    Object.defineProperty(doc.documentElement, 'scrollHeight', { configurable: true, value: 400 })
    // frame height stub:
    Object.defineProperty(frame.element, 'clientHeight', { configurable: true, value: 200 })
    await frame.trigger('load')
    expect((frame.element as HTMLElement).style.transform).toMatch(/scale\(0\.5\)/)
    wrapper.unmount()
  })
})
