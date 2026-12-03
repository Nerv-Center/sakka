import { describe, expect, it } from 'vitest'
import { config, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import ByteSizeInput from './ByteSizeInput.vue'
import OptionSelect from './OptionSelect.vue'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

const GB = 1073741824
const MB = 1048576

function unitOf(w: ReturnType<typeof mount>) {
  return w.findComponent(OptionSelect).props('modelValue')
}

async function type(w: ReturnType<typeof mount>, text: string) {
  const input = w.get('input')
  ;(input.element as HTMLInputElement).value = text
  await input.trigger('input')
  await input.trigger('change')
}

describe('ByteSizeInput', () => {
  it('shows whole GiB values in GB', () => {
    const w = mount(ByteSizeInput, { props: { modelValue: 2 * GB } })
    expect((w.get('input').element as HTMLInputElement).value).toBe('2')
    expect(unitOf(w)).toBe('GB')
  })

  it('shows other values in MB', () => {
    const w = mount(ByteSizeInput, { props: { modelValue: 5 * MB } })
    expect((w.get('input').element as HTMLInputElement).value).toBe('5')
    expect(unitOf(w)).toBe('MB')
  })

  it('shows an empty input with the placeholder for no limit', () => {
    for (const modelValue of [null, 0]) {
      const w = mount(ByteSizeInput, { props: { modelValue, placeholder: 'No limit' } })
      expect((w.get('input').element as HTMLInputElement).value).toBe('')
      expect(w.get('input').attributes('placeholder')).toBe('No limit')
    }
  })

  it('starts an empty input in the given empty unit', async () => {
    const w = mount(ByteSizeInput, { props: { modelValue: null, emptyUnit: 'MB' } })
    expect(unitOf(w)).toBe('MB')
    await type(w, '5')
    expect(w.emitted('update:modelValue')?.at(-1)).toEqual([5 * MB])
    const set = mount(ByteSizeInput, { props: { modelValue: 2 * GB, emptyUnit: 'MB' } })
    expect(unitOf(set)).toBe('GB')
  })

  it('emits bytes for a number in GB', async () => {
    const w = mount(ByteSizeInput, { props: { modelValue: null } })
    w.findComponent(OptionSelect).vm.$emit('update:modelValue', 'GB')
    await w.vm.$nextTick()
    await type(w, '2')
    expect(w.emitted('update:modelValue')?.at(-1)).toEqual([2147483648])
  })

  it('emits bytes for a number in MB', async () => {
    const w = mount(ByteSizeInput, { props: { modelValue: null } })
    w.findComponent(OptionSelect).vm.$emit('update:modelValue', 'MB')
    await w.vm.$nextTick()
    await type(w, '5')
    expect(w.emitted('update:modelValue')?.at(-1)).toEqual([5242880])
  })

  it('emits null when cleared', async () => {
    const w = mount(ByteSizeInput, { props: { modelValue: 2 * GB } })
    await type(w, '')
    expect(w.emitted('update:modelValue')?.at(-1)).toEqual([null])
  })

  it('emits nothing while typing, only on change', async () => {
    const w = mount(ByteSizeInput, { props: { modelValue: null } })
    const input = w.get('input')
    ;(input.element as HTMLInputElement).value = '3'
    await input.trigger('input')
    expect(w.emitted('update:modelValue')).toBeUndefined()
  })

  it('converts the typed number when the unit changes', async () => {
    const w = mount(ByteSizeInput, { props: { modelValue: 5 * MB } })
    w.findComponent(OptionSelect).vm.$emit('update:modelValue', 'GB')
    await w.vm.$nextTick()
    expect(w.emitted('update:modelValue')?.at(-1)).toEqual([5 * GB])
  })

  it('passes disabled and invalid to the controls', () => {
    const w = mount(ByteSizeInput, { props: { modelValue: MB, disabled: true, invalid: true } })
    expect(w.get('input').attributes('disabled')).toBeDefined()
    expect(w.get('input').attributes('aria-invalid')).toBe('true')
    expect(w.findComponent(OptionSelect).props('disabled')).toBe(true)
  })

  it('names the unit select Unit and keeps the chosen unit in its name', () => {
    const w = mount(ByteSizeInput, { props: { modelValue: 2 * GB }, attachTo: document.body })
    const trigger = w.get('button[aria-haspopup="listbox"]')
    const ids = (trigger.attributes('aria-labelledby') ?? '').split(' ').filter(Boolean)
    const name = ids.map(id => document.getElementById(id)?.textContent?.trim()).join(' ')
    expect(name).toBe('Unit GB')
    w.unmount()
  })
})
