import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '../../i18n/locales/en.json'
import LeftAppRail from './LeftAppRail.vue'

// Create a test instance of i18n
const i18n = createI18n({
  legacy: false,
  locale: 'en',
  fallbackLocale: 'en',
  messages: { en },
})

describe('LeftAppRail', () => {
  it('renders all icon slots', () => {
    const wrapper = mount(LeftAppRail, {
      props: {
        saveState: 'saved',
        showPreview: false,
        showRail: false,
        focusModeAvailable: true,
        userInitial: 'N',
      },
      global: {
        plugins: [i18n],
      },
    })
    expect(wrapper.find('[data-testid="left-rail-back"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="left-rail-save-dot"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="left-rail-preview"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="left-rail-focus"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="left-rail-prefs"]').exists()).toBe(true)
  })

  it('emits go-back when back is clicked', async () => {
    const wrapper = mount(LeftAppRail, {
      props: { saveState: 'saved', showPreview: false, showRail: false, focusModeAvailable: true, userInitial: 'N' },
      global: {
        plugins: [i18n],
      },
    })
    await wrapper.find('[data-testid="left-rail-back"]').trigger('click')
    expect(wrapper.emitted('go-back')).toHaveLength(1)
  })

  it('focus button has disabled attribute when focusModeAvailable=false', () => {
    const wrapper = mount(LeftAppRail, {
      props: { saveState: 'saved', showPreview: false, showRail: false, focusModeAvailable: false, userInitial: 'N' },
      global: {
        plugins: [i18n],
      },
    })
    const btn = wrapper.find('[data-testid="left-rail-focus"]')
    expect(btn.attributes('aria-disabled')).toBe('true')
  })

  it('save dot reflects color from saveState', () => {
    const wrapper = mount(LeftAppRail, {
      props: { saveState: 'dirty', showPreview: false, showRail: false, focusModeAvailable: true, userInitial: 'N' },
      global: {
        plugins: [i18n],
      },
    })
    const dot = wrapper.find('[data-testid="left-rail-save-dot-indicator"]')
    expect(dot.classes().some(c => c.includes('admin-warning') || c.includes('amber') || c.includes('yellow'))).toBe(true)
  })
})
