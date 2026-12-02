import { describe, it, expect, afterEach, beforeEach, vi } from 'vitest'
import { mount, flushPromises, enableAutoUnmount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '../../i18n/locales/en.json'
import ColorSeedInput from './ColorSeedInput.vue'
import { fakeUsePopover, popoverCall } from '../../../test/fake-use-popover'

// Opening from the swatch, light dismiss, Escape, focus return and placement
// are mood-web's usePopover, tested there in real browsers; these tests check
// what the input hands it.
const usePopover = vi.hoisted(() => vi.fn())
vi.mock('mood-web/vue', () => ({ usePopover }))

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })

// Stub vue-color's ChromePicker so tests don't depend on its internals.
const ChromePickerStub = {
  props: ['modelValue'],
  emits: ['update:modelValue'],
  template: `<div class="cm-stub" data-testid="chrome-picker" @click="$emit('update:modelValue', { hex: '#00ff00' })"></div>`,
}

enableAutoUnmount(afterEach)
beforeEach(() => {
  usePopover.mockReset()
  usePopover.mockImplementation(fakeUsePopover())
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

  it('hands mood-web its picker panel, opened by the swatch', () => {
    const w = makeWrapper()
    const call = popoverCall(usePopover)
    expect(call.trigger.value).toBe(w.get('button.swatch').element)
    expect(call.panel.value).toBe(w.get('[data-color-picker]').element)
  })

  it('renders the picker panel in place, so it works inside a modal dialog', () => {
    const w = makeWrapper()
    expect(w.get('[data-color-picker]').element.parentElement).toBe(w.element)
  })

  it('renders the picker once opened', async () => {
    const w = makeWrapper()
    expect(w.find('[data-testid="chrome-picker"]').exists()).toBe(false)
    popoverCall(usePopover).controller().open()
    await flushPromises()
    expect(w.find('[data-color-picker] [data-testid="chrome-picker"]').exists()).toBe(true)
  })

  it('emits update:modelValue when the picker changes', async () => {
    const w = makeWrapper()
    popoverCall(usePopover).controller().open()
    await flushPromises()
    await w.get('[data-testid="chrome-picker"]').trigger('click')
    expect(w.emitted('update:modelValue')?.at(-1)).toEqual(['#00ff00'])
  })

  it('previews picker updates but emits one terminal change when the popover closes', async () => {
    const w = makeWrapper()
    const controller = popoverCall(usePopover).controller()
    controller.open()
    await flushPromises()
    await w.get('[data-testid="chrome-picker"]').trigger('click')
    expect(w.emitted('change')).toBeUndefined()

    controller.close()
    await flushPromises()
    expect(w.emitted('change')).toEqual([['#00ff00']])
    controller.open()
    await flushPromises()
    controller.close()
    await flushPromises()
    expect(w.emitted('change')).toHaveLength(1)
  })

  it('keeps Escape from the row around it but leaves it to the browser, which closes the picker', async () => {
    const w = makeWrapper()
    popoverCall(usePopover).controller().open()
    await flushPromises()
    const outer = vi.fn()
    document.body.addEventListener('keydown', outer)
    const escape = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })
    w.get('[data-testid="chrome-picker"]').element.dispatchEvent(escape)
    document.body.removeEventListener('keydown', outer)
    expect(outer).not.toHaveBeenCalled()
    expect(escape.defaultPrevented).toBe(false)
  })

  it('keeps Escape on the swatch from the row while the picker is open, where focus stays as the user drags in it', async () => {
    const w = makeWrapper()
    const outer = vi.fn()
    document.body.addEventListener('keydown', outer)
    const escape = () => {
      const event = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })
      w.get('button.swatch').element.dispatchEvent(event)
      return event
    }
    try {
      popoverCall(usePopover).controller().open()
      await flushPromises()
      expect(escape().defaultPrevented).toBe(false)
      expect(outer).not.toHaveBeenCalled()

      // Closed, the row's own Escape (cancel an override) gets the key at once,
      // before mood-web reports the close.
      popoverCall(usePopover).controller().close()
      escape()
      expect(outer).toHaveBeenCalledTimes(1)
    } finally {
      document.body.removeEventListener('keydown', outer)
    }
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
