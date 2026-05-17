import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '../../i18n/locales/en.json'
import SelectionFormatBar from './SelectionFormatBar.vue'

const i18n = createI18n({
  legacy: false,
  locale: 'en',
  fallbackLocale: 'en',
  messages: { en },
})

describe('SelectionFormatBar', () => {
  it('renders five buttons when visible', () => {
    const w = mount(SelectionFormatBar, { props: { visible: true, top: 100, left: 50 }, global: { plugins: [i18n] } })
    expect(w.find('[data-testid="selfmt-bold"]').exists()).toBe(true)
    expect(w.find('[data-testid="selfmt-italic"]').exists()).toBe(true)
    expect(w.find('[data-testid="selfmt-strike"]').exists()).toBe(true)
    expect(w.find('[data-testid="selfmt-code"]').exists()).toBe(true)
    expect(w.find('[data-testid="selfmt-link"]').exists()).toBe(true)
  })

  it('renders nothing when invisible', () => {
    const w = mount(SelectionFormatBar, { props: { visible: false, top: 100, left: 50 }, global: { plugins: [i18n] } })
    expect(w.find('[data-testid="selfmt-bold"]').exists()).toBe(false)
  })

  it('clicking bold emits format with "bold"', async () => {
    const w = mount(SelectionFormatBar, { props: { visible: true, top: 100, left: 50 }, global: { plugins: [i18n] } })
    await w.find('[data-testid="selfmt-bold"]').trigger('click')
    expect(w.emitted('format')?.[0]).toEqual(['bold'])
  })
})
