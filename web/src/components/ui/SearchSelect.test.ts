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

describe('SearchSelect remote options', () => {
  const options = [{ name: 'Alpha', slug: 'a' }, { name: 'Beta', slug: 'b' }]

  it('emits search with empty text when opened, and keeps every option the parent supplies', async () => {
    const w = mount(SearchSelect, { props: { modelValue: '', options, remote: true } })
    await w.get('.select-trigger').trigger('click')
    expect(w.emitted('search')).toEqual([['']])
    await w.get('input[role="combobox"]').setValue('zzz')
    expect(w.emitted('search')).toEqual([[''], ['zzz']])
    expect(w.findAll('[role="option"]').map(o => o.text())).toEqual(['Alpha', 'Beta'])
  })

  it('filters the options itself, and emits no search, when not remote', async () => {
    const w = mount(SearchSelect, { props: { modelValue: '', options } })
    await w.get('.select-trigger').trigger('click')
    await w.get('input[role="combobox"]').setValue('alp')
    expect(w.emitted('search')).toBeUndefined()
    expect(w.findAll('[role="option"]').map(o => o.text())).toEqual(['Alpha'])
  })
})

describe('SearchSelect inline tag input', () => {
  const mountInline = (extra: Record<string, unknown> = {}) =>
    mount(SearchSelect, { props: { modelValue: ['kitty'], options: [], multiple: true, creatable: true, ...extra }, attachTo: document.body })

  it('adds the typed text on a click outside, and removes the last chip on Backspace, by default', async () => {
    const w = mountInline()
    await w.get('input').setValue('felis')
    document.body.dispatchEvent(new MouseEvent('mousedown', { bubbles: true }))
    expect(w.emitted('update:modelValue')).toEqual([[['kitty', 'felis']]])
    const empty = mountInline()
    await empty.get('input').trigger('keydown', { key: 'Backspace' })
    expect(empty.emitted('update:modelValue')).toEqual([[[]]])
  })

  it('with enter-only, adds on Enter and nothing else', async () => {
    const w = mountInline({ enterOnly: true })
    const input = w.get('input')
    await input.setValue('felis')
    document.body.dispatchEvent(new MouseEvent('mousedown', { bubbles: true }))
    await input.trigger('keydown', { key: ',' })
    expect(w.emitted('update:modelValue')).toBeUndefined()
    await input.setValue('')
    await input.trigger('keydown', { key: 'Backspace' })
    expect(w.emitted('update:modelValue')).toBeUndefined()
    await input.setValue('felis')
    await input.trigger('keydown', { key: 'Enter' })
    expect(w.emitted('update:modelValue')).toEqual([[['kitty', 'felis']]])
  })

  it('names a chip remove button with the label function', () => {
    const w = mountInline({ chipRemoveLabel: (value: string) => `Remove alias ${value}` })
    expect(w.find('button[aria-label="Remove alias kitty"]').exists()).toBe(true)
  })
})

describe('SearchSelect loading state', () => {
  it('shows a loading row, not No results, while a remote search is pending', async () => {
    const w = mount(SearchSelect, { props: { modelValue: '', options: [], remote: true, loading: true } })
    await w.get('.select-trigger').trigger('click')
    expect(w.text()).toContain('Loading...')
    expect(w.text()).not.toContain('No results')
    await w.setProps({ loading: false })
    expect(w.text()).toContain('No results')
  })
})

