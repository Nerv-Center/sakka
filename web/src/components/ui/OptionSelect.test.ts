import { afterAll, afterEach, beforeAll, describe, expect, it } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import OptionSelect from './OptionSelect.vue'
import { installPopoverPolyfill } from '../../../test/popover-polyfill'

enableAutoUnmount(afterEach)
let removePolyfill = () => {}
beforeAll(() => { removePolyfill = installPopoverPolyfill() })
afterAll(() => removePolyfill())
const global = { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] }
const options = ['Alpha', 'Beta', 'Gamma'].map((label, i) => ({ value: String(i), label }))

// Opening, the highlight, typeahead and Escape are mood-web's combobox; these tests check what OptionSelect hands
// it: the chosen option, the options and what a choice emits.
async function mountSelect(props: Record<string, unknown> = {}) {
  const w = mount(OptionSelect, { props: { modelValue: '1', options, placeholder: 'Role', ...props }, global, attachTo: document.body })
  await flushPromises()
  return w
}

const highlighted = (w: Awaited<ReturnType<typeof mountSelect>>) =>
  w.findAll('[role="option"]').filter(o => o.attributes('data-active') !== undefined).map(o => o.attributes('data-value'))

describe('OptionSelect on the combobox', () => {
  it('is a combobox button that names itself and the chosen option', async () => {
    const w = await mountSelect({ ariaLabel: 'Role' })
    const trigger = w.get('.select-trigger')
    expect(trigger.element.tagName).toBe('BUTTON')
    expect(trigger.attributes('role')).toBe('combobox')
    expect(trigger.text()).toBe('Beta')
    const name = (trigger.attributes('aria-labelledby') ?? '').split(' ').map(id => document.getElementById(id)?.textContent?.trim()).join(' ')
    expect(name).toBe('Role Beta')
  })

  it('opens on Enter with the chosen option highlighted', async () => {
    const w = await mountSelect()
    const trigger = w.get('.select-trigger')
    await trigger.trigger('keydown', { key: 'Enter' })
    await flushPromises()
    expect(trigger.attributes('aria-expanded')).toBe('true')
    expect(highlighted(w)).toEqual(['1'])
  })

  it('emits the next value after ArrowDown and Enter', async () => {
    const w = await mountSelect()
    const trigger = w.get('.select-trigger')
    await trigger.trigger('keydown', { key: 'Enter' })
    await trigger.trigger('keydown', { key: 'ArrowDown' })
    await trigger.trigger('keydown', { key: 'Enter' })
    expect(w.emitted('update:modelValue')).toEqual([['2']])
  })

  it('highlights the option a typed first letter matches', async () => {
    const w = await mountSelect({ modelValue: '' })
    const trigger = w.get('.select-trigger')
    await trigger.trigger('keydown', { key: 'Enter' })
    await trigger.trigger('keydown', { key: 'g' })
    await flushPromises()
    expect(highlighted(w)).toEqual(['2'])
  })

  it('does not open or emit while disabled', async () => {
    const w = await mountSelect({ disabled: true })
    const trigger = w.get('.select-trigger')
    await trigger.trigger('keydown', { key: 'Enter' })
    await trigger.trigger('click')
    await flushPromises()
    expect(trigger.attributes('aria-expanded')).not.toBe('true')
    expect(w.emitted('update:modelValue')).toBeUndefined()
  })

  it('closes when it becomes disabled while open', async () => {
    const w = await mountSelect()
    const trigger = w.get('.select-trigger')
    await trigger.trigger('keydown', { key: 'Enter' })
    await flushPromises()
    expect(trigger.attributes('aria-expanded')).toBe('true')
    await w.setProps({ disabled: true })
    await flushPromises()
    expect(trigger.attributes('aria-expanded')).toBe('false')
  })

  it('closes on Escape and keeps the value', async () => {
    const w = await mountSelect()
    const trigger = w.get('.select-trigger')
    await trigger.trigger('keydown', { key: 'Enter' })
    await flushPromises()
    expect(trigger.attributes('aria-expanded')).toBe('true')
    await trigger.trigger('keydown', { key: 'Escape' })
    await flushPromises()
    expect(trigger.attributes('aria-expanded')).toBe('false')
    expect(w.emitted('update:modelValue')).toBeUndefined()
    expect(trigger.text()).toBe('Beta')
  })

  it('clears when the chosen option is chosen again, unless clearable is off', async () => {
    for (const [clearable, expected] of [[true, ''], [false, '1']] as const) {
      const w = await mountSelect({ clearable })
      const trigger = w.get('.select-trigger')
      await trigger.trigger('keydown', { key: 'Enter' })
      await trigger.trigger('keydown', { key: 'Enter' })
      expect(w.emitted('update:modelValue')).toEqual([[expected]])
    }
  })

  it('shows a value that changes from outside as the chosen option', async () => {
    const w = await mountSelect()
    await w.setProps({ modelValue: '2' })
    await flushPromises()
    const trigger = w.get('.select-trigger')
    expect(trigger.text()).toBe('Gamma')
    await trigger.trigger('keydown', { key: 'Enter' })
    await flushPromises()
    expect(highlighted(w)).toEqual(['2'])
  })
})
