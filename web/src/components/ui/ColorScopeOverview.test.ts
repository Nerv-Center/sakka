import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import ColorScopeOverview from './ColorScopeOverview.vue'

const groups = [
  { name: 'surface', label: 'Surfaces', colors: [{ name: 'paper', label: 'Paper', value: '#fafafa' }] },
  { name: 'text', label: 'Text', colors: [{ name: 'ink', label: 'Ink', value: '#222222' }] },
]

describe('ColorScopeOverview', () => {
  it('opens a group from a button named after it', async () => {
    const w = mount(ColorScopeOverview, {
      props: { groups },
      global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] },
    })
    const buttons = w.findAll('button')
    expect(buttons.map(b => b.attributes('type'))).toEqual(['button', 'button'])
    expect(buttons[0]!.text()).toContain('Surfaces')
    expect(buttons[1]!.text()).toContain('Text')
    await buttons[1]!.trigger('click')
    expect(w.emitted('select')).toEqual([['text']])
  })

  // The squares' titles and the arrow would become part of the button's name otherwise.
  it('hides the colour squares and the arrow from a screen reader', () => {
    const w = mount(ColorScopeOverview, {
      props: { groups },
      global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] },
    })
    const square = w.get('button [title="Paper"]')
    expect(square.element.closest('[aria-hidden="true"]')).not.toBeNull()
    expect(w.get('button').element.closest('[aria-hidden="true"]')).toBeNull()
    expect(w.get('button').text()).toMatch(/^Surfaces\s*1 color/)
    const arrow = w.get('button').findAll('span').filter(span => span.text() === '\u203a').at(-1)!
    expect(arrow.attributes('aria-hidden')).toBe('true')
  })
})
