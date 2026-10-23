import { describe, it, expect, afterEach } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '../../i18n/locales/en.json'
import ColorSeedInput from './ColorSeedInput.vue'

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })

// Stub vue-color's ChromePicker so tests don't depend on its internals.
const ChromePickerStub = {
  props: ['modelValue'],
  emits: ['update:modelValue'],
  template: `<div class="cm-stub" data-testid="chrome-picker" @click="$emit('update:modelValue', { hex: '#00ff00' })"></div>`,
}

afterEach(() => {
  // Teleport renders into body; clean any leftover popovers between tests.
  document.body.querySelectorAll('[data-color-picker]').forEach((el) => el.remove())
})

describe('ColorSeedInput', () => {
  function makeWrapper(overrides = {}) {
    return mount(ColorSeedInput, {
      props: { modelValue: '#1e3d6f', ...overrides },
      attachTo: document.body,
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

  it('names its controls after the label it is given', () => {
    const w = makeWrapper({ label: 'Background color' })
    expect(w.get('input[type="text"]').attributes('aria-label')).toBe('Background color')
    expect(w.get('button.swatch').attributes('aria-label')).toBe('Background color picker')
  })

  it('swatch background reflects the modelValue', () => {
    const w = makeWrapper({ modelValue: '#a04848' })
    const swatch = w.find('button.swatch').element as HTMLButtonElement
    expect(swatch.getAttribute('style')).toContain('#a04848')
  })

  it('text input reflects the modelValue', () => {
    const w = makeWrapper({ modelValue: '#a04848' })
    expect((w.find('input[type="text"]').element as HTMLInputElement).value).toBe('#a04848')
  })

  it('clicking the swatch teleports the picker popover into the body', async () => {
    const w = makeWrapper()
    expect(document.body.querySelector('[data-color-picker]')).toBeNull()
    await w.find('button.swatch').trigger('click')
    const popover = document.body.querySelector('[data-color-picker]')
    expect(popover).not.toBeNull()
    expect(popover!.querySelector('[data-testid="chrome-picker"]')).not.toBeNull()
  })

  it('clicking the swatch again closes the popover', async () => {
    const w = makeWrapper()
    await w.find('button.swatch').trigger('click')
    expect(document.body.querySelector('[data-color-picker]')).not.toBeNull()
    await w.find('button.swatch').trigger('click')
    expect(document.body.querySelector('[data-color-picker]')).toBeNull()
  })

  it('emits update:modelValue when the picker changes', async () => {
    const w = makeWrapper()
    await w.find('button.swatch').trigger('click')
    const cm = document.body.querySelector('[data-testid="chrome-picker"]') as HTMLElement
    cm.click()
    await w.vm.$nextTick()
    expect(w.emitted('update:modelValue')?.at(-1)).toEqual(['#00ff00'])
  })

  it('previews picker updates but emits one terminal change when the popover closes', async () => {
    const w = makeWrapper()
    await w.find('button.swatch').trigger('click')
    const cm = document.body.querySelector('[data-testid="chrome-picker"]') as HTMLElement
    cm.click()
    await w.vm.$nextTick()
    expect(w.emitted('change')).toBeUndefined()

    await w.find('button.swatch').trigger('click')
    expect(w.emitted('change')).toEqual([['#00ff00']])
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

  it('puts the stored color back over text that is not a hex color', async () => {
    const w = makeWrapper()
    const text = w.find('input[type="text"]')
    await text.setValue('bluish')
    await text.trigger('blur')
    expect(w.emitted('change')).toBeUndefined()
    expect((text.element as HTMLInputElement).value).toBe('#1e3d6f')
  })

  it('with emitInvalid, keeps text that is not a hex color and emits it as a change', async () => {
    const w = makeWrapper({ emitInvalid: true })
    const text = w.find('input[type="text"]')
    await text.setValue('bluish')
    await text.trigger('keydown', { key: 'Enter' })
    expect(w.emitted('change')).toEqual([['bluish']])
    expect(w.emitted('update:modelValue')).toBeUndefined()
    expect((text.element as HTMLInputElement).value).toBe('bluish')
  })

  it('with emitInvalid, an emptied field still goes back to the stored color', async () => {
    const w = makeWrapper({ emitInvalid: true })
    const text = w.find('input[type="text"]')
    await text.setValue('')
    await text.trigger('blur')
    expect(w.emitted('change')).toBeUndefined()
    expect((text.element as HTMLInputElement).value).toBe('#1e3d6f')
  })

  it('with clearable, an emptied field clears the color', async () => {
    const w = makeWrapper({ clearable: true })
    const text = w.find('input[type="text"]')
    await text.setValue('')
    await text.trigger('blur')
    expect(w.emitted('update:modelValue')).toEqual([['']])
    expect(w.emitted('change')).toEqual([['']])
    expect((text.element as HTMLInputElement).value).toBe('')
  })

  it('forwards disabled and row status attributes to both focus targets', () => {
    const w = makeWrapper({ disabled: true, ariaDescribedby: 'row-help', ariaBusy: 'true', ariaInvalid: 'true' })
    for (const control of [w.get('button.swatch'), w.get('input[type="text"]')]) {
      expect(control.attributes('disabled')).toBeDefined()
      expect(control.attributes('aria-describedby')).toBe('row-help')
      expect(control.attributes('aria-busy')).toBe('true')
      expect(control.attributes('aria-invalid')).toBe('true')
    }
  })
})
