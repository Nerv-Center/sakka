import { describe, it, expect, vi } from 'vitest'
import { mount, flushPromises, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

vi.mock('@/api/client', () => ({ register: vi.fn(), getLoginTheme: vi.fn().mockResolvedValue(null) }))
vi.mock('vue-router', () => ({
  useRouter: () => ({ push: vi.fn() }),
  useRoute: () => ({ path: '/register', query: {}, hash: '' }),
}))
vi.mock('@/composables/useAuth', () => ({ useAuth: () => ({ loadUser: vi.fn() }) }))

import RegisterPage from './RegisterPage.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

describe('RegisterPage brand mark', () => {
  it('shows the さ mark, hidden from screen readers', async () => {
    const wrapper = mount(RegisterPage, { global: { stubs: { AuthShell: { template: '<div><slot /></div>' }, RouterLink: true } } })
    await flushPromises()
    const logo = wrapper.find('.logo')
    expect(logo.text()).toBe('さ')
    expect(logo.attributes('aria-hidden')).toBe('true')
  })
})
