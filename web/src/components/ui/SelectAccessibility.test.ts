import { afterAll, afterEach, beforeAll, describe, expect, it } from 'vitest'
import { mount, enableAutoUnmount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import SearchSelect from './SearchSelect.vue'
import OptionSelect from './OptionSelect.vue'
import MultiSelect from './MultiSelect.vue'
import { installPopoverPolyfill } from '../../../test/popover-polyfill'

enableAutoUnmount(afterEach)
// OptionSelect runs mood-web's combobox, which needs the popover API that happy-dom lacks.
let removePolyfill = () => {}
beforeAll(() => { removePolyfill = installPopoverPolyfill() })
afterAll(() => removePolyfill())
const global = { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] }
const options = ['Alpha', 'Beta', 'Gamma'].map((label, i) => ({ value: String(i), label }))
const searchOptions = options.map(o => ({ slug: o.value, name: o.label }))

describe('SearchSelect keyboard and accessibility', () => {
  it('supports a searchless picker from its trigger through selection and focus return', async () => {
    const w = mount(SearchSelect, { props: { modelValue: '', options: searchOptions, searchable: false }, global, attachTo: document.body })
    const trigger = w.get('.select-trigger')
    await trigger.trigger('keydown', { key: 'ArrowDown' })
    const list = w.get('[role="listbox"]')
    expect(trigger.attributes('aria-expanded')).toBe('true')
    expect(trigger.attributes('aria-controls')).toBe(list.attributes('id'))
    expect(document.activeElement).toBe(list.element)
    await list.trigger('keydown', { key: 'End' })
    expect(list.attributes('aria-activedescendant')).toBe(w.findAll('[role="option"]')[2]!.attributes('id'))
    await list.trigger('keydown', { key: 'Enter' })
    expect(w.emitted('update:modelValue')?.at(-1)).toEqual(['2'])
    expect(trigger.attributes('aria-expanded')).toBe('false')
    expect(document.activeElement).toBe(trigger.element)
  })

  it('connects the searchable combobox to options and restores focus on Escape', async () => {
    const w = mount(SearchSelect, { props: { modelValue: '1', options: searchOptions, ariaLabel: 'Space' }, global, attachTo: document.body })
    await w.get('.select-trigger').trigger('click')
    const input = w.get('input')
    expect(input.attributes('role')).toBe('combobox')
    expect(input.attributes('aria-label')).toBe('Space')
    expect(input.attributes('aria-controls')).toBe(w.get('[role="listbox"]').attributes('id'))
    await input.setValue('Gamma')
    await input.trigger('keydown', { key: 'ArrowDown' })
    expect(input.attributes('aria-activedescendant')).toBe(w.get('[role="option"]').attributes('id'))
    await input.trigger('keydown', { key: 'Escape' })
    expect(w.find('[role="listbox"]').exists()).toBe(false)
    expect(w.emitted('update:modelValue')).toBeUndefined()
    expect(document.activeElement).toBe(w.get('.select-trigger').element)
  })

  it('selects options on click, including assistive-technology synthesized clicks', async () => {
    const w = mount(SearchSelect, { props: { modelValue: '', options: searchOptions }, global })
    await w.get('.select-trigger').trigger('click')
    await w.findAll('[role="option"]')[1]!.trigger('click')
    expect(w.emitted('update:modelValue')?.at(-1)).toEqual(['1'])
  })

  it('announces multi-selection and does not close after a keyboard toggle', async () => {
    const w = mount(SearchSelect, { props: { modelValue: ['0'], options: searchOptions, multiple: true, multiDisplay: 'dropdown', searchable: false }, global })
    await w.get('.select-trigger').trigger('click')
    const list = w.get('[role="listbox"]')
    expect(list.attributes('aria-multiselectable')).toBe('true')
    expect(w.findAll('[role="option"]')[0]!.attributes('aria-selected')).toBe('true')
    await list.trigger('keydown', { key: 'End' })
    await list.trigger('keydown', { key: ' ' })
    expect(w.emitted('update:modelValue')?.at(-1)).toEqual([['0', '2']])
    expect(w.get('.select-trigger').attributes('aria-expanded')).toBe('true')
  })

  it('disables inline input and removal, and closes when disabled while open', async () => {
    const w = mount(SearchSelect, { props: { modelValue: ['0'], options: searchOptions, multiple: true, disabled: true }, global })
    expect(w.get('input').attributes('disabled')).toBeDefined()
    expect(w.get('[data-testid="tag-chip"] button').attributes('disabled')).toBeDefined()
    await w.get('[data-testid="tag-chip"] button').trigger('click')
    expect(w.emitted('update:modelValue')).toBeUndefined()
    await w.setProps({ multiple: false, modelValue: '0', disabled: false })
    await w.get('.select-trigger').trigger('click')
    await w.setProps({ disabled: true })
    expect(w.find('[role="listbox"]').exists()).toBe(false)
  })

  it('exposes a separate keyboard-accessible clear button and unique list IDs', async () => {
    const a = mount(SearchSelect, { props: { modelValue: '0', options: searchOptions }, global })

    expect(a.find('button button, button [role="button"]').exists()).toBe(false)
    const clear = a.get('button[aria-label="Clear"]')
    await clear.trigger('click')
    expect(a.emitted('update:modelValue')?.at(-1)).toEqual([''])
    const pair = mount({
      components: { SearchSelect },
      data: () => ({ options: searchOptions }),
      template: '<div><SearchSelect model-value="0" :options="options" /><SearchSelect model-value="0" :options="options" /></div>',
    }, { global })
    const triggers = pair.findAll('.select-trigger')
    await triggers[0]!.trigger('click')
    await triggers[1]!.trigger('click')
    const lists = pair.findAll('[role="listbox"]')
    expect(lists[0]!.attributes('id')).not.toBe(lists[1]!.attributes('id'))
  })
})

describe('MultiSelect accessibility', () => {
  it('opens a labelled list, navigates by keyboard, and dismisses without changing selection', async () => {
    const w = mount(MultiSelect, { props: { modelValue: ['0'], options, placeholder: 'Role' }, global, attachTo: document.body })
    const trigger = w.get('.select-trigger')
    await trigger.trigger('keydown', { key: 'ArrowDown' })
    const list = w.get('[role="listbox"]')
    expect(list.attributes('aria-label')).toBe('Role')
    expect(trigger.attributes('aria-controls')).toBe(list.attributes('id'))
    expect(document.activeElement).toBe(list.element)
    await list.trigger('keydown', { key: 'g' })
    expect(list.attributes('aria-activedescendant')).toBe(w.findAll('[role="option"]')[2]!.attributes('id'))
    await list.trigger('keydown', { key: 'Escape' })
    expect(trigger.attributes('aria-expanded')).toBe('false')
    expect(document.activeElement).toBe(trigger.element)
    expect(w.emitted('update:modelValue')).toBeUndefined()
  })
})

describe('OptionSelect accessibility', () => {
  it('opens a labelled list on its combobox trigger and dismisses without changing selection', async () => {
    const w = mount(OptionSelect, { props: { modelValue: '0', options, placeholder: 'Role' }, global, attachTo: document.body })
    const trigger = w.get('.select-trigger')
    ;(trigger.element as HTMLElement).focus()
    await trigger.trigger('keydown', { key: 'ArrowDown' })
    const list = w.get('[role="listbox"]')
    expect(list.attributes('aria-label')).toBe('Role')
    expect(trigger.attributes('role')).toBe('combobox')
    expect(trigger.attributes('aria-controls')).toBe(list.attributes('id'))
    expect(document.activeElement).toBe(trigger.element)
    await trigger.trigger('keydown', { key: 'g' })
    expect(w.findAll('[role="option"]')[2]!.attributes('data-active')).toBeDefined()
    await trigger.trigger('keydown', { key: 'Escape' })
    expect(trigger.attributes('aria-expanded')).toBe('false')
    expect(document.activeElement).toBe(trigger.element)
    expect(w.emitted('update:modelValue')).toBeUndefined()
  })
})

describe.each([['OptionSelect', OptionSelect, '0'], ['MultiSelect', MultiSelect, ['0']]] as const)('%s in a filter sheet', (_name, component, value) => {
  it('exposes chip selection and enforces disabled controls in a filter sheet', async () => {
    const w = mount(component as typeof OptionSelect, { props: { modelValue: value as string, options, disabled: true }, global: { ...global, provide: { 'filter-sheet': true } } })
    const chip = w.get('button')
    expect(chip.attributes('aria-pressed')).toBe('true')
    expect(chip.attributes('disabled')).toBeDefined()
    await chip.trigger('click')
    expect(w.emitted('update:modelValue')).toBeUndefined()
  })
})

it('OptionSelect respects clearable=false for a repeated choice in both layouts', async () => {
  for (const inSheet of [false, true]) {
    const w = mount(OptionSelect, { props: { modelValue: '0', options, clearable: false }, global: { ...global, provide: { 'filter-sheet': inSheet } } })
    if (!inSheet) await w.get('.select-trigger').trigger('click')
    const option = inSheet ? w.get('button') : w.get('[role="option"]')
    await option.trigger('click')
    expect(w.emitted('update:modelValue')?.flat() ?? []).not.toContain('')
  }
})

it('MultiSelect clears from a keyboard-accessible footer outside the listbox', async () => {
  const w = mount(MultiSelect, { props: { modelValue: ['0'], options }, global })
  await w.get('.select-trigger').trigger('click')
  const clear = w.get('[data-testid="ms-clear"]')
  expect(clear.element.closest('[role="listbox"]')).toBeNull()
  await clear.trigger('click')
  expect(w.emitted('update:modelValue')?.at(-1)).toEqual([[]])
})

it('SearchSelect remains focusable but blocks changes during an asynchronous commit', async () => {
  const w = mount(SearchSelect, { props: { modelValue: '0', options: searchOptions, searchable: false }, global, attachTo: document.body })
  const trigger = w.get('.select-trigger')
  await trigger.trigger('click')
  await w.findAll('[role="option"]')[1]!.trigger('click')
  await w.setProps({ disabled: true, ariaBusy: 'true' })
  expect(trigger.attributes('disabled')).toBeUndefined()
  expect(trigger.attributes('aria-disabled')).toBe('true')
  expect(document.activeElement).toBe(trigger.element)
  await trigger.trigger('click')
  await trigger.trigger('keydown', { key: 'ArrowDown' })
  expect(w.find('[role="listbox"]').exists()).toBe(false)
  expect(w.emitted('update:modelValue')).toHaveLength(1)
  await w.setProps({ disabled: false, ariaBusy: 'false' })
  expect(document.activeElement).toBe(trigger.element)
})

it('returns focus to the tag input when the focused remove button disappears', async () => {
  const w = mount({
    components: { SearchSelect },
    data: () => ({ values: ['0'], options: searchOptions }),
    template: '<SearchSelect v-model="values" :options="options" multiple />',
  }, { global, attachTo: document.body })
  const remove = w.get('[data-testid="tag-chip"] button')
  ;(remove.element as HTMLButtonElement).focus()
  await remove.trigger('click')
  expect(w.find('[data-testid="tag-chip"]').exists()).toBe(false)
  expect(document.activeElement).toBe(w.get('input').element)
})
