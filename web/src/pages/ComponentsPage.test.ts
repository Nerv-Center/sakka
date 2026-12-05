import { afterEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import PageHeader from '@/components/ui/PageHeader.vue'

vi.mock('@/api/client', () => ({ listComponents: vi.fn(async () => []) }))
vi.mock('vue-router', () => ({
  useRoute: () => ({ params: { slug: 'default' } }),
  useRouter: () => ({ push: vi.fn() }),
}))

import ComponentsPage from './ComponentsPage.vue'

enableAutoUnmount(afterEach)

describe('components page header', () => {
  it('starts with one shared page header titled Components', async () => {
    const w = mount(ComponentsPage, { global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
    await flushPromises()
    expect(w.findAll('h1')).toHaveLength(1)
    expect(w.getComponent(PageHeader).get('h1').text()).toBe('Components')
  })
})
