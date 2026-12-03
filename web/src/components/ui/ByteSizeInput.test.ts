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

/** What a browser reports for text a number input cannot read ("abc"):
 *  an empty value with `validity.badInput` set. */
async function typeUnreadable(w: ReturnType<typeof mount>) {
  const input = w.get('input')
  Object.defineProperty(input.element, 'validity', { value: { badInput: true }, configurable: true })
  ;(input.element as HTMLInputElement).value = ''
  await input.trigger('input')
  await input.trigger('change')
  Object.defineProperty(input.element, 'validity', { value: { badInput: false }, configurable: true })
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

  describe('invalid text', () => {
    it('keeps a number that is too small for its unit in the box', async () => {
      const w = mount(ByteSizeInput, { props: { modelValue: null, emptyUnit: 'MB' } })
      await type(w, '0.0000001')
      expect((w.get('input').element as HTMLInputElement).value).toBe('0.0000001')
    })

    it('marks unreadable text invalid and emits no value', async () => {
      const w = mount(ByteSizeInput, { props: { modelValue: 5 * MB } })
      await typeUnreadable(w)
      expect(w.emitted('update:modelValue')).toBeUndefined()
      expect(w.emitted('update:invalid')).toEqual([[true]])
      expect(w.get('input').attributes('aria-invalid')).toBe('true')
      expect(w.get('input').classes()).toContain('ring-admin-danger')
    })

    it('marks a positive number that rounds to 0 bytes invalid', async () => {
      const w = mount(ByteSizeInput, { props: { modelValue: null, emptyUnit: 'MB' } })
      await type(w, '0.0000001')
      expect(w.emitted('update:modelValue')).toBeUndefined()
      expect(w.emitted('update:invalid')).toEqual([[true]])
      expect(w.get('input').attributes('aria-invalid')).toBe('true')
    })

    it('marks a negative number invalid', async () => {
      const w = mount(ByteSizeInput, { props: { modelValue: null } })
      await type(w, '-3')
      expect(w.emitted('update:modelValue')).toBeUndefined()
      expect(w.get('input').attributes('aria-invalid')).toBe('true')
    })

    it('keeps the text and the mark until the text is fixed', async () => {
      const w = mount(ByteSizeInput, { props: { modelValue: 5 * MB } })
      await typeUnreadable(w)
      w.findComponent(OptionSelect).vm.$emit('update:modelValue', 'GB')
      await w.vm.$nextTick()
      expect(w.get('input').attributes('aria-invalid')).toBe('true')
      expect(w.emitted('update:modelValue')).toBeUndefined()
      await type(w, '5')
      expect(w.emitted('update:modelValue')?.at(-1)).toEqual([5 * GB])
      expect(w.emitted('update:invalid')?.at(-1)).toEqual([false])
      expect(w.get('input').attributes('aria-invalid')).toBeUndefined()
    })

    it('marks the text invalid when a unit change rounds it to 0 bytes', async () => {
      const w = mount(ByteSizeInput, { props: { modelValue: null } })
      await type(w, '0.0000001')
      expect(w.emitted('update:modelValue')?.at(-1)).toEqual([107])
      w.findComponent(OptionSelect).vm.$emit('update:modelValue', 'MB')
      await w.vm.$nextTick()
      expect(w.emitted('update:modelValue')).toHaveLength(1)
      expect(w.emitted('update:invalid')).toEqual([[true]])
      expect(w.get('input').attributes('aria-invalid')).toBe('true')
    })
  })
})
