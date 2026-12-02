import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { defineComponent, h } from 'vue'
import { mount, flushPromises, enableAutoUnmount } from '@vue/test-utils'
import { useColorPicker } from './useColorPicker'
import { fakeUsePopover, popoverCall } from '../../test/fake-use-popover'

// Light dismiss, Escape and placement are mood-web's usePopover, tested there
// in real browsers; these tests check how the keyed open state drives it.
const usePopover = vi.hoisted(() => vi.fn())
vi.mock('mood-web/vue', () => ({ usePopover }))

enableAutoUnmount(afterEach)
beforeEach(() => {
  usePopover.mockReset()
  usePopover.mockImplementation(fakeUsePopover())
})

function mountPicker() {
  let picker!: ReturnType<typeof useColorPicker>
  const w = mount(defineComponent({
    setup() {
      picker = useColorPicker()
      return () => h('div', [
        h('button', { class: 'a' }), h('button', { class: 'b' }),
        h('div', { ref: picker.pickerPanel, class: 'panel' }),
      ])
    },
  }), { attachTo: document.body })
  return { w, picker, a: w.get('.a').element as HTMLElement, b: w.get('.b').element as HTMLElement }
}

describe('useColorPicker', () => {
  it('hands mood-web its panel, with no trigger: many swatches share it', () => {
    const { w } = mountPicker()
    const call = popoverCall(usePopover)
    expect(call.panel.value).toBe(w.get('.panel').element)
    expect(call.trigger.value).toBeNull()
  })

  it('opens next to the swatch pressed and closes on a second press of it', async () => {
    const { picker, a } = mountPicker()
    picker.togglePicker('primary', a)
    await flushPromises()
    const call = popoverCall(usePopover)
    expect(picker.openPicker.value).toBe('primary')
    expect(call.controller().isOpen).toBe(true)
    expect((call.options().anchor as () => unknown)()).toBe(a)
    expect(call.options().offset).toBe(4)

    picker.togglePicker('primary', a)
    await flushPromises()
    expect(picker.openPicker.value).toBeNull()
    expect(call.controller().isOpen).toBe(false)
  })

  it('moves to another swatch while open', async () => {
    const { picker, a, b } = mountPicker()
    picker.togglePicker('primary', a)
    await flushPromises()
    picker.togglePicker('accent', b)
    await flushPromises()
    const call = popoverCall(usePopover)
    expect(picker.openPicker.value).toBe('accent')
    expect(call.controller().isOpen).toBe(true)
    expect(call.controller().repositions).toBe(1)
    expect((call.options().anchor as () => unknown)()).toBe(b)
  })

  it('clears the open name when mood-web closes the picker (Escape, a press outside)', async () => {
    const { picker, a } = mountPicker()
    picker.togglePicker('primary', a)
    await flushPromises()
    popoverCall(usePopover).controller().close()
    expect(picker.openPicker.value).toBeNull()
  })

  it('closes the picker when the caller clears the open name', async () => {
    const { picker, a } = mountPicker()
    picker.togglePicker('primary', a)
    await flushPromises()
    picker.openPicker.value = null
    await flushPromises()
    expect(popoverCall(usePopover).controller().isOpen).toBe(false)
  })
})
