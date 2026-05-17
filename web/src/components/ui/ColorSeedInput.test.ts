import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '../../i18n/locales/en.json'
import ColorSeedInput from './ColorSeedInput.vue'

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })

describe('ColorSeedInput', () => {
  function makeWrapper(overrides = {}) {
    return mount(ColorSeedInput, {
      props: { modelValue: '#1e3d6f', ...overrides },
      global: { plugins: [i18n] },
    })
  }

  it('renders both color and text inputs', () => {
    const w = makeWrapper()
    expect(w.find('input[type="color"]').exists()).toBe(true)
    expect(w.find('input[type="text"]').exists()).toBe(true)
  })

  it('color input reflects the modelValue', () => {
    const w = makeWrapper({ modelValue: '#a04848' })
    expect((w.find('input[type="color"]').element as HTMLInputElement).value).toBe('#a04848')
  })

  it('text input reflects the modelValue', () => {
    const w = makeWrapper({ modelValue: '#a04848' })
    expect((w.find('input[type="text"]').element as HTMLInputElement).value).toBe('#a04848')
  })

  it('emits update:modelValue when color input changes', async () => {
    const w = makeWrapper()
    const color = w.find('input[type="color"]')
    await color.setValue('#a04848')
    expect(w.emitted('update:modelValue')?.at(-1)).toEqual(['#a04848'])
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
    // Should not emit; the text field reverts on blur
    expect(w.emitted('update:modelValue')).toBeUndefined()
  })
})
