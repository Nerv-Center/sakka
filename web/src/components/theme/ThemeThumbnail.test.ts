import { afterEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import ThemeThumbnail from './ThemeThumbnail.vue'

enableAutoUnmount(afterEach)

const color = { r: 36, g: 24, b: 16, a: 1 }
const palette = { paper: color, ink: color, accent: { r: 212, g: 166, b: 74, a: 1 }, muted: color, rule: color, panel: color }
function render(value: unknown) {
  return mount(ThemeThumbnail, { props: { theme: 'codex', palette: value as typeof palette }, global: {
    plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
  } })
}

describe('palette thumbnail', () => {
  it('draws an app-owned sample using numeric colors without requests or theme elements', () => {
    const fetch = vi.spyOn(globalThis, 'fetch')
    const wrapper = render(palette)
    expect(wrapper.attributes('data-state')).toBe('ready')
    expect(wrapper.element.style.getPropertyValue('--sample-bg')).toBe('rgba(36, 24, 16, 1)')
    expect(wrapper.element.style.getPropertyValue('--sample-accent')).toBe('rgba(212, 166, 74, 1)')
    expect(wrapper.findAll('iframe, script, style, link, img, video, audio, object, embed')).toHaveLength(0)
    expect(fetch).not.toHaveBeenCalled()
    fetch.mockRestore()
  })

  it('uses an honest fallback for missing or malformed palettes', () => {
    for (const value of [null, undefined, {}, { ...palette, paper: 'red' }, { ...palette, paper: { ...color, r: 'url(https://example.invalid)' } }, { ...palette, paper: { ...color, a: NaN } }]) {
      const wrapper = render(value)
      expect(wrapper.attributes('data-state')).toBe('unavailable')
      expect(wrapper.text()).toContain('Colors unavailable')
      expect(wrapper.attributes('style') ?? '').not.toContain('--sample-')
      wrapper.unmount()
    }
  })

  it('rejects every out-of-range channel and extra property without CSS serialization', () => {
    for (const key of ['r', 'g', 'b'] as const) {
      for (const value of [-1, 256, 1.5, Infinity, NaN, '12']) {
        expect(render({ ...palette, paper: { ...color, [key]: value } }).attributes('data-state')).toBe('unavailable')
      }
    }
    for (const a of [-0.1, 1.1, Infinity, NaN, '1']) {
      expect(render({ ...palette, paper: { ...color, a } }).attributes('data-state')).toBe('unavailable')
    }
    expect(render({ ...palette, paper: { ...color, background: 'url(https://example.invalid)' } }).attributes('data-state')).toBe('unavailable')
    expect(render({ ...palette, extra: color }).attributes('data-state')).toBe('unavailable')
  })

  it('updates only the sample when palette props change', async () => {
    const wrapper = render(palette)
    await wrapper.setProps({ palette: { ...palette, accent: { r: 255, g: 176, b: 0, a: 0.5 } } })
    expect(wrapper.element.style.getPropertyValue('--sample-accent')).toBe('rgba(255, 176, 0, 0.5)')
  })
})
