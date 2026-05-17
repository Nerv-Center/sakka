import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '../../i18n/locales/en.json'
import TopBar from './TopBar.vue'

// Create a test instance of i18n
const i18n = createI18n({
  legacy: false,
  locale: 'en',
  fallbackLocale: 'en',
  messages: { en },
})

describe('TopBar', () => {
  it('renders breadcrumb segments', () => {
    const wrapper = mount(TopBar, {
      props: { space: 'drafts', category: 'essays', slug: 'borrow', savedAt: '2m ago' },
      global: {
        plugins: [i18n],
      },
    })
    expect(wrapper.text()).toContain('drafts')
    expect(wrapper.text()).toContain('essays')
    expect(wrapper.text()).toContain('borrow')
  })

  it('renders saved-at text', () => {
    const wrapper = mount(TopBar, {
      props: { space: 'drafts', category: 'essays', slug: 'borrow', savedAt: '2m ago' },
      global: {
        plugins: [i18n],
      },
    })
    expect(wrapper.text()).toContain('2m ago')
  })

  it('emits navigate when breadcrumb space clicked', async () => {
    const wrapper = mount(TopBar, {
      props: { space: 'drafts', category: 'essays', slug: 'borrow', savedAt: '' },
      global: {
        plugins: [i18n],
      },
    })
    await wrapper.find('[data-testid="top-bar-crumb-space"]').trigger('click')
    expect(wrapper.emitted('navigate')?.[0]).toEqual([{ space: 'drafts' }])
  })

  it('search input is disabled (Phase 3 placeholder)', () => {
    const wrapper = mount(TopBar, {
      props: { space: 'drafts', category: 'essays', slug: 'borrow', savedAt: '' },
      global: {
        plugins: [i18n],
      },
    })
    const search = wrapper.find('[data-testid="top-bar-search"]')
    expect((search.element as HTMLInputElement).disabled).toBe(true)
  })
})
