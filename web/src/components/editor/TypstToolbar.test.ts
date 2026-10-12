import { describe, it, expect, afterEach } from 'vitest'
import { mount, enableAutoUnmount, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '../../i18n/locales/en.json'
import TypstToolbar from './TypstToolbar.vue'

const i18n = createI18n({
  legacy: false,
  locale: 'en',
  fallbackLocale: 'en',
  messages: { en },
})

enableAutoUnmount(afterEach)

describe('TypstToolbar', () => {
  it('names the groups for assistive technology', () => {
    const w = mount(TypstToolbar, { global: { plugins: [i18n] } })
    expect(w.findAll('[role="group"]').map(g => g.attributes('aria-label')))
      .toEqual(['Text', 'Paragraphs', 'Insert'])
  })

  it('reveals the group and action on keyboard focus and dismisses with Escape', async () => {
    const w = mount(TypstToolbar, { attachTo: document.body, global: { plugins: [i18n] } })
    const bold = w.get('[data-testid="toolbar-btn-bold"]')
    ;(bold.element as HTMLButtonElement).focus()
    await flushPromises()
    const tooltip = document.body.querySelector('[role="tooltip"]')
    expect(tooltip?.textContent).toBe('Text: Bold')
    expect(bold.attributes('aria-describedby')).toBe(tooltip?.id)
    await bold.trigger('keydown', { key: 'Escape' })
    expect(document.body.querySelector('[role="tooltip"]')).toBeNull()
    expect(document.activeElement).toBe(bold.element)
    expect(w.emitted('insert')).toBeUndefined()
  })

  it('exposes whether More inserts is open', async () => {
    const w = mount(TypstToolbar, { global: { plugins: [i18n] } })
    const more = w.get('[data-testid="toolbar-more-btn"]')
    expect(more.attributes('aria-expanded')).toBe('false')
    await more.trigger('click')
    expect(more.attributes('aria-expanded')).toBe('true')
  })

  it('renders three groups', () => {
    const w = mount(TypstToolbar, { global: { plugins: [i18n] } })
    expect(w.find('[data-testid="toolbar-group-format"]').exists()).toBe(true)
    expect(w.find('[data-testid="toolbar-group-structure"]').exists()).toBe(true)
    expect(w.find('[data-testid="toolbar-group-insert"]').exists()).toBe(true)
  })

  it('renders More button at end of Insert group', () => {
    const w = mount(TypstToolbar, { global: { plugins: [i18n] } })
    expect(w.find('[data-testid="toolbar-more-btn"]').exists()).toBe(true)
  })

  it('clicking a button emits insert with insertion id', async () => {
    const w = mount(TypstToolbar, { global: { plugins: [i18n] } })
    await w.find('[data-testid="toolbar-btn-bold"]').trigger('click')
    expect(w.emitted('insert')?.[0]).toEqual(['bold'])
  })

  it('clicking More opens dropdown with more-group items', async () => {
    const w = mount(TypstToolbar, { global: { plugins: [i18n] } })
    await w.find('[data-testid="toolbar-more-btn"]').trigger('click')
    expect(w.find('[data-testid="toolbar-more-btn-carousel"]').exists()).toBe(true)
    expect(w.find('[data-testid="toolbar-more-btn-compare"]').exists()).toBe(true)
  })

  it('More dropdown item click emits insert and closes', async () => {
    const w = mount(TypstToolbar, { global: { plugins: [i18n] } })
    await w.find('[data-testid="toolbar-more-btn"]').trigger('click')
    await w.find('[data-testid="toolbar-more-btn-carousel"]').trigger('click')
    expect(w.emitted('insert')?.[0]).toEqual(['carousel'])
    expect(w.find('[data-testid="toolbar-more-btn-carousel"]').exists()).toBe(false)
  })
})
