import { describe, it, expect } from 'vitest'
import { mount, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]
import MultiSelect from './MultiSelect.vue'

const opts = [
  { value: 'a', label: 'Alpha' },
  { value: 'b', label: 'Beta' },
  { value: 'c', label: 'Gamma' },
]

describe('MultiSelect', () => {
  it('shows the all-label when nothing is selected', () => {
    const w = mount(MultiSelect, { props: { modelValue: [], options: opts, allLabel: 'Categories: all' } })
    expect(w.text()).toContain('Categories: all')
  })
  it('toggles membership and emits the updated array', async () => {
    const w = mount(MultiSelect, { props: { modelValue: [], options: opts } })
    await w.find('.select-trigger').trigger('click')
    const rows = w.findAll('[data-testid="ms-option"]')
    await rows[0]!.trigger('mousedown')          // select 'a'
    expect(w.emitted('update:modelValue')![0]).toEqual([['a']])
    await w.setProps({ modelValue: ['a'] })
    await rows[2]!.trigger('mousedown')          // add 'c'
    expect(w.emitted('update:modelValue')![1]).toEqual([['a', 'c']])
  })
  it('deselects a selected value', async () => {
    const w = mount(MultiSelect, { props: { modelValue: ['a', 'b'], options: opts } })
    await w.find('.select-trigger').trigger('click')
    await w.findAll('[data-testid="ms-option"]')[0]!.trigger('mousedown')  // remove 'a'
    expect(w.emitted('update:modelValue')![0]).toEqual([['b']])
  })
  it('labels one selection with its option label and many with a count', async () => {
    const one = mount(MultiSelect, { props: { modelValue: ['b'], options: opts } })
    expect(one.text()).toContain('Beta')
    const many = mount(MultiSelect, { props: { modelValue: ['a', 'b'], options: opts } })
    expect(many.text()).toContain('2 selected')
  })
  it('clear resets to empty', async () => {
    const w = mount(MultiSelect, { props: { modelValue: ['a', 'b'], options: opts } })
    await w.find('.select-trigger').trigger('click')
    await w.find('[data-testid="ms-clear"]').trigger('mousedown')
    expect(w.emitted('update:modelValue')!.at(-1)).toEqual([[]])
  })
})
