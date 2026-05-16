import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '../../i18n/locales/en.json'
import SlashCommandPopover from './SlashCommandPopover.vue'

const i18n = createI18n({
  legacy: false,
  locale: 'en',
  fallbackLocale: 'en',
  messages: { en },
})

describe('SlashCommandPopover', () => {
  it('renders items based on query', () => {
    const w = mount(SlashCommandPopover, {
      props: { visible: true, query: 'h1', top: 100, left: 50 },
      global: { plugins: [i18n] },
    })
    expect(w.text()).toContain('Heading 1')
  })

  it('Enter selects the first item', async () => {
    const w = mount(SlashCommandPopover, {
      props: { visible: true, query: 'h1', top: 100, left: 50 },
      global: { plugins: [i18n] },
    })
    const root = w.find('[role="listbox"]').element as HTMLElement
    expect(root).not.toBeNull()
    const evt = new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })
    root.dispatchEvent(evt)
    expect(w.emitted('pick')?.[0]).toEqual(['h1'])
  })

  it('ArrowDown then Enter picks the next item', async () => {
    const w = mount(SlashCommandPopover, {
      props: { visible: true, query: '', top: 100, left: 50 },
      global: { plugins: [i18n] },
    })
    const root = w.find('[role="listbox"]').element as HTMLElement
    root.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true }))
    root.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))
    expect(w.emitted('pick')).toHaveLength(1)
  })

  it('Escape emits dismiss', async () => {
    const w = mount(SlashCommandPopover, {
      props: { visible: true, query: '', top: 100, left: 50 },
      global: { plugins: [i18n] },
    })
    const root = w.find('[role="listbox"]').element as HTMLElement
    root.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))
    expect(w.emitted('dismiss')).toHaveLength(1)
  })
})
