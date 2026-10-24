import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import UiEditor from './UiEditor.vue'

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })

function render(busy: boolean) {
  return mount(UiEditor, {
    props: {
      groups: [{ key: 'colors', label: 'Colors', icon: 'i-carbon-color-palette' }],
      activeGroup: 'colors',
      isDirty: false,
      saving: false,
      saveStatus: 'idle',
      busy,
    },
    slots: { config: '<input class="field">' },
    global: { plugins: [i18n] },
  })
}

describe('UiEditor', () => {
  // A load that replaces the controls' values would overwrite an edit made
  // while it runs, so the controls take no input until it ends.
  it('takes no input in the controls while busy', () => {
    const body = render(true).get('.panel-body')
    expect(body.attributes('inert')).toBeDefined()
    expect(body.attributes('aria-busy')).toBe('true')
  })

  it('takes input when not busy', () => {
    const body = render(false).get('.panel-body')
    expect(body.attributes('inert')).toBeUndefined()
    expect(body.attributes('aria-busy')).toBeUndefined()
  })
})
