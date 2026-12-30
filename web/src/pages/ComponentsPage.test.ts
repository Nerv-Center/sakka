import { afterEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import PageHeader from '@/components/ui/PageHeader.vue'

vi.mock('@/api/client', () => ({ listComponents: vi.fn(async () => []) }))
vi.mock('vue-router', () => ({
  useRoute: () => ({ params: { slug: 'default' } }),
  RouterLink: { props: ['to'], template: '<a :href="to"><slot /></a>' },
}))

import ComponentsPage from './ComponentsPage.vue'
import { listComponents } from '@/api/client'

enableAutoUnmount(afterEach)

describe('components page header', () => {
  it('starts with one shared page header titled Components', async () => {
    const w = mount(ComponentsPage, { global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
    await flushPromises()
    expect(w.findAll('h1')).toHaveLength(1)
    expect(w.getComponent(PageHeader).get('h1').text()).toBe('Components')
  })
})

describe('components cards', () => {
  it('shows each component by its label alone and still finds it by internal name', async () => {
    vi.mocked(listComponents).mockResolvedValueOnce([
      { name: 'spoiler', label: 'Spoiler', icon: 'i-carbon-view-off' },
      { name: 'carousel', label: 'Carousel', icon: 'i-carbon-carousel-horizontal' },
    ])
    const w = mount(ComponentsPage, { global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
    await flushPromises()
    expect(w.findAll('h3').map(h => h.text())).toEqual(['Spoiler', 'Carousel'])
    expect(w.text()).not.toContain('spoiler')
    await w.get('input[type="search"]').setValue('spoiler')
    expect(w.findAll('h3').map(h => h.text())).toEqual(['Spoiler'])
  })

  it('makes each card a link to its component, with no control inside', async () => {
    vi.mocked(listComponents).mockResolvedValueOnce([
      { name: 'spoiler', label: 'Spoiler', icon: 'i-carbon-view-off' },
      { name: 'carousel', label: 'Carousel', icon: 'i-carbon-carousel-horizontal' },
    ])
    const w = mount(ComponentsPage, { global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
    await flushPromises()
    const links = w.findAll('a')
    expect(links.map(a => [a.text(), a.attributes('href')])).toEqual([
      ['Spoiler', '/admin/themes/default/components/spoiler'],
      ['Carousel', '/admin/themes/default/components/carousel'],
    ])
    expect(w.findAll('a a, a button, a input, a [tabindex]')).toHaveLength(0)
  })
})
