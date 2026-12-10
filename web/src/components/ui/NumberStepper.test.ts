import { describe, it, expect } from 'vitest'
import { mount, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]
import NumberStepper from './NumberStepper.vue'

describe('NumberStepper', () => {
  it('shows the value and steps it up and down', async () => {
    const w = mount(NumberStepper, { props: { modelValue: 6 } })
    expect((w.find('[data-testid="stepper-value"]').element as HTMLInputElement).value).toBe('6')
    await w.find('[data-testid="stepper-inc"]').trigger('click')
    expect(w.emitted('update:modelValue')?.[0]).toEqual([7])
    await w.find('[data-testid="stepper-dec"]').trigger('click')
    expect(w.emitted('update:modelValue')?.[1]).toEqual([5])
  })

  it('uses a fractional step for buttons and arrow keys', async () => {
    const w = mount(NumberStepper, { props: { modelValue: 0.2, min: 0, max: 1, step: 0.1 } })
    await w.find('[data-testid="stepper-inc"]').trigger('click')
    expect(w.emitted('update:modelValue')?.[0]).toEqual([0.3])
    await w.find('[data-testid="stepper-value"]').trigger('keydown', { key: 'ArrowDown' })
    expect(w.emitted('update:modelValue')?.[1]).toEqual([0.1])
  })

  it('puts row ARIA state on every actual control', () => {
    const w = mount(NumberStepper, {
      props: {
        modelValue: 6,
        ariaDescribedby: 'row-description',
        ariaBusy: 'true',
        ariaInvalid: 'true',
      },
    })
    for (const selector of ['[data-testid="stepper-dec"]', '[data-testid="stepper-value"]', '[data-testid="stepper-inc"]']) {
      expect(w.get(selector).attributes('aria-describedby')).toBe('row-description')
      expect(w.get(selector).attributes('aria-busy')).toBe('true')
    }
    expect(w.get('[data-testid="stepper-value"]').attributes('aria-invalid')).toBe('true')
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
    expect((val.element as HTMLInputElement).value).toBe('6')
    expect(val.classes()).toContain('is-placeholder')
    await w.find('[data-testid="stepper-inc"]').trigger('click')
    expect(w.emitted('update:modelValue')?.[0]).toEqual([7])
  })

  it('keeps an unset placeholder as plain digits that can be edited', async () => {
    const w = mount(NumberStepper, { props: { modelValue: null, placeholder: 1000, max: 10000 } })
    const input = w.find('[data-testid="stepper-value"]')
    const shown = (input.element as HTMLInputElement).value
    expect(shown).toBe('1000')
    // Deleting the last digit must give 100. Grouped text breaks this:
    // "1,000" becomes "1,00", which does not parse, and German "1.000"
    // becomes "1.00", which Number() reads as 1.
    await input.setValue(shown.slice(0, -1))
    expect(w.emitted('update:modelValue')?.at(-1)).toEqual([100])
  })

  it('unset with no placeholder shows a dash and steps set the minimum', async () => {
    const w = mount(NumberStepper, { props: { modelValue: null, min: 0 } })
    expect((w.find('[data-testid="stepper-value"]').element as HTMLInputElement).value).toBe('—')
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

  it('showReset=false hides the reset button even when a value is set', () => {
    const w = mount(NumberStepper, { props: { modelValue: 9, showReset: false } })
    expect(w.find('[data-testid="stepper-reset"]').exists()).toBe(false)
  })

  it('typing a value into the input emits the parsed number', async () => {
    const w = mount(NumberStepper, { props: { modelValue: 6 } })
    await w.find('[data-testid="stepper-value"]').setValue('40')
    expect(w.emitted('update:modelValue')?.at(-1)).toEqual([40])
  })

  it('typing above max clamps to max; typing below min clamps to min', async () => {
    const w = mount(NumberStepper, { props: { modelValue: 6, min: 2, max: 10 } })
    const input = w.find('[data-testid="stepper-value"]')
    await input.setValue('99')
    expect(w.emitted('update:modelValue')?.at(-1)).toEqual([10])
    await input.setValue('0')
    expect(w.emitted('update:modelValue')?.at(-1)).toEqual([2])
  })

  it('ArrowUp on the input steps up by 1 and respects max', async () => {
    const w = mount(NumberStepper, { props: { modelValue: 6 } })
    await w.find('[data-testid="stepper-value"]').trigger('keydown', { key: 'ArrowUp' })
    expect(w.emitted('update:modelValue')?.[0]).toEqual([7])

    const atMax = mount(NumberStepper, { props: { modelValue: 9, max: 10 } })
    const input = atMax.find('[data-testid="stepper-value"]')
    await input.trigger('keydown', { key: 'ArrowUp' })
    expect(atMax.emitted('update:modelValue')?.[0]).toEqual([10])
    await input.trigger('keydown', { key: 'ArrowUp' })
    expect(atMax.emitted('update:modelValue')?.[1]).toEqual([10])
  })

  it('clearing the input and blurring falls back to the prior value, not NaN', async () => {
    const w = mount(NumberStepper, { props: { modelValue: 6 } })
    const input = w.find('[data-testid="stepper-value"]')
    await input.setValue('')
    await input.trigger('blur')
    const last = w.emitted('update:modelValue')?.at(-1)
    expect(last).toEqual([6])
    expect(last?.[0]).not.toBeNaN()
  })

  it('clearing the input and blurring falls back to min when nothing was set', async () => {
    const w = mount(NumberStepper, { props: { modelValue: null, min: 3 } })
    const input = w.find('[data-testid="stepper-value"]')
    await input.setValue('')
    await input.trigger('blur')
    expect(w.emitted('update:modelValue')?.at(-1)).toEqual([3])
  })

  it('disabled blocks the input and every button natively', () => {
    const w = mount(NumberStepper, { props: { modelValue: 6, disabled: true } })
    expect(w.find('[data-testid="stepper-dec"]').attributes('disabled')).toBeDefined()
    expect(w.find('[data-testid="stepper-inc"]').attributes('disabled')).toBeDefined()
    expect(w.find('[data-testid="stepper-value"]').attributes('disabled')).toBeDefined()
    expect(w.find('[data-testid="stepper-reset"]').attributes('disabled')).toBeDefined()
  })

  it('disabled guards every mutating handler against a click/keydown/blur/reset that bypasses native gating', async () => {
    // Mounted tests dispatch events directly on the node, bypassing native
    // disabled/focus gating (a real browser never delivers these to a
    // disabled control at all) — same reasoning as ToggleSwitch's own
    // disabled guard. Click/keydown/blur/reset all read the CURRENT
    // `effective`/`draft` state rather than an externally-forced one, so
    // both the emit AND the displayed value are provably unchanged.
    const w = mount(NumberStepper, { props: { modelValue: 6, disabled: true } })
    await w.find('[data-testid="stepper-inc"]').trigger('click')
    await w.find('[data-testid="stepper-dec"]').trigger('click')
    await w.find('[data-testid="stepper-value"]').trigger('keydown', { key: 'ArrowUp' })
    await w.find('[data-testid="stepper-value"]').trigger('blur')
    await w.find('[data-testid="stepper-reset"]').trigger('click')

    expect(w.emitted('update:modelValue')).toBeUndefined()
    expect((w.find('[data-testid="stepper-value"]').element as HTMLInputElement).value).toBe('6')
  })

  it('disabled guards onInput too, so no value escapes even if an input event is forced through', async () => {
    // setValue() writes the DOM node's raw .value directly before dispatching
    // 'input' — the same low-level mechanism real typing uses, but a real
    // disabled input never receives real keystrokes in the first place (the
    // browser blocks them before any JS runs), so this exercises the
    // handler-level guard specifically, not a scenario reachable by a user.
    // Only the emit is asserted: onInput's guard returns before touching
    // `draft`, but the raw DOM `.value` this raw write left behind is a
    // test-only artifact of bypassing Vue's own :value binding, not
    // something a disabled, uneditable control needs to defend.
    const w = mount(NumberStepper, { props: { modelValue: 6, disabled: true } })
    await w.find('[data-testid="stepper-value"]').setValue('99')
    expect(w.emitted('update:modelValue')).toBeUndefined()
  })

  describe('strict', () => {
    const value = (w: ReturnType<typeof mount>) =>
      (w.find('[data-testid="stepper-value"]').element as HTMLInputElement).value

    it('emits nothing while typing, then the typed number on Enter or blur', async () => {
      const w = mount(NumberStepper, { props: { modelValue: 6, min: 1, max: 100, strict: true } })
      const input = w.find('[data-testid="stepper-value"]')
      await input.setValue('4')
      await input.setValue('40')
      expect(w.emitted('update:modelValue')).toBeUndefined()
      await input.trigger('keydown', { key: 'Enter' })
      expect(w.emitted('update:modelValue')).toEqual([[40]])
      await input.setValue('041')
      await input.trigger('blur')
      expect(w.emitted('update:modelValue')?.at(-1)).toEqual([41])
      expect(value(w)).toBe('41')
    })

    it('reports text outside the bounds or not a number, and keeps it for correcting', async () => {
      const w = mount(NumberStepper, { props: { modelValue: 6, min: 1, max: 100, strict: true } })
      const input = w.find('[data-testid="stepper-value"]')
      for (const typed of ['0', '-5', '101', 'abc']) {
        await input.setValue(typed)
        await input.trigger('blur')
        expect(w.emitted('invalid')?.at(-1)).toEqual([typed])
        expect(value(w)).toBe(typed)
      }
      expect(w.emitted('update:modelValue')).toBeUndefined()
    })

    it('restores the current value when the text is cleared', async () => {
      const w = mount(NumberStepper, { props: { modelValue: 6, strict: true } })
      const input = w.find('[data-testid="stepper-value"]')
      await input.setValue('')
      await input.trigger('blur')
      expect(w.emitted('update:modelValue')).toBeUndefined()
      expect(w.emitted('invalid')).toBeUndefined()
      expect(value(w)).toBe('6')
    })

    it('shows the value the parent saved, even while focused', async () => {
      const w = mount(NumberStepper, { props: { modelValue: 6, strict: true } })
      const input = w.find('[data-testid="stepper-value"]')
      await input.trigger('focus')
      await input.setValue('9')
      await input.trigger('keydown', { key: 'Enter' })
      await w.setProps({ modelValue: 9 })
      await w.setProps({ modelValue: 12 })
      expect(value(w)).toBe('12')
    })

    it('still steps and clamps with the buttons', async () => {
      const w = mount(NumberStepper, { props: { modelValue: 99, max: 100, strict: true } })
      await w.find('[data-testid="stepper-inc"]').trigger('click')
      await w.find('[data-testid="stepper-inc"]').trigger('click')
      expect(w.emitted('update:modelValue')).toEqual([[100], [100]])
    })
  })
})
