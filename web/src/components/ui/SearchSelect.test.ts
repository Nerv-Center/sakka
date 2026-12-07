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

describe('SearchSelect unavailable options', () => {
  const options = [
    { name: 'Local', slug: 'local' },
    { name: 'Archive', slug: 'archive', unavailable: true },
  ]
  async function openList(slots: Record<string, string> = {}) {
    const w = mount(SearchSelect, { props: { modelValue: '', options, disabledKey: 'unavailable' }, slots })
    await w.get('.select-trigger').trigger('click')
    return w
  }
  const option = (w: Awaited<ReturnType<typeof openList>>, label: string) =>
    w.findAll('[role="option"]').find(o => o.text().startsWith(label))!

  it('marks an option the disabledKey names as unavailable and ignores a click on it', async () => {
    const w = await openList()
    expect(option(w, 'Archive').attributes('aria-disabled')).toBe('true')
    expect(option(w, 'Local').attributes('aria-disabled')).toBeUndefined()
    await option(w, 'Archive').trigger('click')
    expect(w.emitted('update:modelValue')).toBeUndefined()
    await option(w, 'Local').trigger('click')
    expect(w.emitted('update:modelValue')).toEqual([['local']])
  })

  it('does not pick an unavailable option with Enter', async () => {
    const w = await openList()
    await option(w, 'Archive').trigger('mousemove')
    await w.get('input').trigger('keydown', { key: 'Enter' })
    expect(w.emitted('update:modelValue')).toBeUndefined()
  })

  it('renders the optionSuffix slot after each option label', async () => {
    const w = await openList({ optionSuffix: '<template #optionSuffix="{ option }"><b data-suffix>{{ option.slug }}</b></template>' })
    expect(option(w, 'Archive').get('[data-suffix]').text()).toBe('archive')
    expect(option(w, 'Archive').text()).toMatch(/^Archive\s*archive$/)
    expect(option(w, 'Local').get('[data-suffix]').text()).toBe('local')
  })
})
