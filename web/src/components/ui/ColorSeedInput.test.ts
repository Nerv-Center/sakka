import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '../../i18n/locales/en.json'
import ColorSeedInput from './ColorSeedInput.vue'

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })

// Stub vue-color's ChromePicker to keep tests deterministic.
// The stub renders a placeholder and exposes a way to trigger the
// update emission, which is the only behavior we care about at the
// ColorSeedInput contract level.
const ChromePickerStub = {
  props: ['modelValue'],
  emits: ['update:modelValue'],
  template: `<div class="cm-stub" data-testid="chrome-picker" @click="$emit('update:modelValue', { hex: '#00ff00' })"></div>`,
}

describe('ColorSeedInput', () => {
  function makeWrapper(overrides = {}) {
    return mount(ColorSeedInput, {
      props: { modelValue: '#1e3d6f', ...overrides },
      global: {
        plugins: [i18n],
        stubs: { ChromePicker: ChromePickerStub },
      },
    })
  }

  it('renders swatch button and hex text input', () => {
    const w = makeWrapper()
    expect(w.find('button.swatch').exists()).toBe(true)
    expect(w.find('input[type="text"]').exists()).toBe(true)
  })

  it('swatch background reflects the modelValue', () => {
    const w = makeWrapper({ modelValue: '#a04848' })
    const swatch = w.find('button.swatch').element as HTMLButtonElement
    // jsdom normalizes the inline style color; check the raw style attr
    expect(swatch.getAttribute('style')).toContain('#a04848')
  })

  it('text input reflects the modelValue', () => {
    const w = makeWrapper({ modelValue: '#a04848' })
    expect((w.find('input[type="text"]').element as HTMLInputElement).value).toBe('#a04848')
  })

  it('clicking the swatch opens the picker popover', async () => {
    const w = makeWrapper()
    expect(w.find('[data-color-picker]').exists()).toBe(false)
    await w.find('button.swatch').trigger('click')
    expect(w.find('[data-color-picker]').exists()).toBe(true)
    expect(w.find('[data-testid="chrome-picker"]').exists()).toBe(true)
  })

  it('clicking again closes the popover', async () => {
    const w = makeWrapper()
    await w.find('button.swatch').trigger('click')
    expect(w.find('[data-color-picker]').exists()).toBe(true)
    await w.find('button.swatch').trigger('click')
    expect(w.find('[data-color-picker]').exists()).toBe(false)
  })

  it('emits update:modelValue when the picker changes', async () => {
    const w = makeWrapper()
    await w.find('button.swatch').trigger('click')
    // The stub emits { hex: '#00ff00' } on click
    await w.find('[data-testid="chrome-picker"]').trigger('click')
    expect(w.emitted('update:modelValue')?.at(-1)).toEqual(['#00ff00'])
  })

  it('emits update:modelValue when text input changes to a valid hex', async () => {
    const w = makeWrapper()
    const text = w.find('input[type="text"]')
    await text.setValue('#00ff00')
    await text.trigger('blur')
    expect(w.emitted('update:modelValue')?.at(-1)).toEqual(['#00ff00'])
  })

  it('does NOT emit update:modelValue when text input has invalid hex', async () => {
    const w = makeWrapper()
    const text = w.find('input[type="text"]')
    await text.setValue('not-hex')
    await text.trigger('blur')
    expect(w.emitted('update:modelValue')).toBeUndefined()
  })
})
