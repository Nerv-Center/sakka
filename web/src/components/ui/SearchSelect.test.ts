import { describe, expect, it } from 'vitest'
import { mount, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import SearchSelect from './SearchSelect.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

const ariaProps = {
  ariaLabel: 'Default visibility',
  ariaDescribedby: 'visibility-description',
  ariaBusy: 'true' as const,
  ariaInvalid: 'true' as const,
}

describe('SearchSelect accessibility', () => {
  it('puts row ARIA state on the single-select trigger', () => {
    const w = mount(SearchSelect, {
      props: {
        modelValue: 'public',
        options: [{ name: 'Public', slug: 'public' }],
        ...ariaProps,
      },
    })
    const trigger = w.get('.select-trigger')
    expect(trigger.attributes('aria-label')).toBe('Default visibility')
    expect(trigger.attributes('aria-describedby')).toBe('visibility-description')
    expect(trigger.attributes('aria-busy')).toBe('true')
    expect(trigger.attributes('aria-invalid')).toBe('true')
    expect(w.attributes('aria-describedby')).toBeUndefined()
  })

  it('puts row ARIA state on the inline multi-select input', () => {
    const w = mount(SearchSelect, {
      props: {
        modelValue: [],
        options: [],
        multiple: true,
        ...ariaProps,
      },
    })
    const input = w.get('input[name="search"]')
    expect(input.attributes('aria-label')).toBe('Default visibility')
    expect(input.attributes('aria-describedby')).toBe('visibility-description')
    expect(input.attributes('aria-busy')).toBe('true')
    expect(input.attributes('aria-invalid')).toBe('true')
  })
})
