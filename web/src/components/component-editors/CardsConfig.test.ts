import { describe, it, expect, vi } from 'vitest'
import { mount, flushPromises, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

vi.mock('@/api/client', () => ({
  getCardStyles: vi.fn().mockResolvedValue([
    { key: 'dominant', has_body: true },
    { key: 'chapter', has_body: true },
  ]),
}))

import CardsConfig from './CardsConfig.vue'

describe('CardsConfig image_style', () => {
  it('offers catalog styles, not the stale enum', async () => {
    const w = mount(CardsConfig, {
      props: {
        config: { image_style: 'dominant' },
        activeGroup: 'image',
        theme: 'vanilla-base',
      },
    })
    await flushPromises()
    const txt = w.text()
    expect(txt).toContain('chapter')
    expect(txt).not.toContain('banner')
    expect(txt).not.toContain('cutout')
  })
})
