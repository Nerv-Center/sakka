import { describe, it, expect } from 'vitest'
import { mount, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]
import NumberStepper from './NumberStepper.vue'

describe('NumberStepper', () => {
  it('shows the value and steps it up and down', async () => {
    const w = mount(NumberStepper, { props: { modelValue: 6 } })
    expect(w.find('[data-testid="stepper-value"]').text()).toBe('6')
    await w.find('[data-testid="stepper-inc"]').trigger('click')
    expect(w.emitted('update:modelValue')?.[0]).toEqual([7])
    await w.find('[data-testid="stepper-dec"]').trigger('click')
    expect(w.emitted('update:modelValue')?.[1]).toEqual([5])
  })

  it('disables the decrement at min and the increment at max', () => {
    const atMin = mount(NumberStepper, { props: { modelValue: 0, min: 0 } })
    expect(atMin.find('[data-testid="stepper-dec"]').attributes('disabled')).toBeDefined()
    expect(atMin.find('[data-testid="stepper-inc"]').attributes('disabled')).toBeUndefined()
    const atMax = mount(NumberStepper, { props: { modelValue: 4, max: 4 } })
    expect(atMax.find('[data-testid="stepper-inc"]').attributes('disabled')).toBeDefined()
  })

  it('unset shows the placeholder default muted and steps from it', async () => {
    // null = "inherit the engine default": the field is absent from the section
    // config. The stepper surfaces the default and stepping makes it concrete.
    const w = mount(NumberStepper, { props: { modelValue: null, placeholder: 6 } })
    const val = w.find('[data-testid="stepper-value"]')
    expect(val.text()).toBe('6')
    expect(val.classes()).toContain('is-placeholder')
    await w.find('[data-testid="stepper-inc"]').trigger('click')
    expect(w.emitted('update:modelValue')?.[0]).toEqual([7])
  })

  it('unset with no placeholder shows a dash and steps set the minimum', async () => {
    const w = mount(NumberStepper, { props: { modelValue: null, min: 0 } })
    expect(w.find('[data-testid="stepper-value"]').text()).toBe('—')
    await w.find('[data-testid="stepper-inc"]').trigger('click')
    expect(w.emitted('update:modelValue')?.[0]).toEqual([1])
  })

  it('reset appears only when a value is set and emits null (back to inherit)', async () => {
    const unset = mount(NumberStepper, { props: { modelValue: null, placeholder: 6 } })
    expect(unset.find('[data-testid="stepper-reset"]').exists()).toBe(false)
    const set = mount(NumberStepper, { props: { modelValue: 9, placeholder: 6 } })
    await set.find('[data-testid="stepper-reset"]').trigger('click')
    expect(set.emitted('update:modelValue')?.[0]).toEqual([null])
  })
})
