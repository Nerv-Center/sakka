import { describe, it, expect, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
vi.mock('@/api/client', () => ({ uploadThemeFont: vi.fn(), deleteThemeFont: vi.fn(), triggerBuild: vi.fn() }))
import FontManager from './FontManager.vue'

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })

describe('FontManager remove button', () => {
  // The font rows take the accent tint on hover; the button draws its own danger tint so its text reads on it.
  it('draws the remove button on the danger tint on hover, not in a fixed red', () => {
    const w = mount(FontManager, {
      props: { families: [{ family: 'Inter', files: [{ filename: 'inter.woff2', format: 'woff2', weight: '400', style: 'normal', size: 4096 }] }], themeSlug: 'my-theme', readOnly: false },
      global: { plugins: [i18n] },
    })
    const button = w.findAll('button').find(b => b.find('svg').exists())!
    expect(button.classes()).toEqual(expect.arrayContaining(['hover:bg-admin-danger-soft', 'hover:text-admin-danger-text']))
    expect(button.classes().filter(c => /red/.test(c))).toEqual([])
  })
})
