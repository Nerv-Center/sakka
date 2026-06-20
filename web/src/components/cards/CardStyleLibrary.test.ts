import { describe, it, expect, vi } from 'vitest'
import { mount, flushPromises, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

vi.mock('@/api/client', () => ({
  getCardStyles: vi.fn().mockResolvedValue([{ key: 'dominant', has_body: true }, { key: 'chapter', has_body: true }]),
}))

import CardStyleLibrary from './CardStyleLibrary.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

describe('CardStyleLibrary', () => {
  it('renders a tile per catalog style plus a New affordance', async () => {
    const w = mount(CardStyleLibrary, {
      props: { theme: 'mytheme' },
      global: { stubs: { RouterLink: { template: '<a><slot/></a>' } } },
    })
    await flushPromises()
    expect(w.findAll('[data-testid="card-lib-tile"]')).toHaveLength(2)
    expect(w.find('[data-testid="card-lib-new"]').exists()).toBe(true)
  })
})
