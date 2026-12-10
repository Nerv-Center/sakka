import { afterEach, describe, expect, it, vi } from 'vitest'
import { defineComponent, h, ref } from 'vue'
import { enableAutoUnmount, mount } from '@vue/test-utils'
import { useButtonTooltip } from './useButtonTooltip'
import ButtonTooltip from '@/components/editor/ButtonTooltip.vue'

enableAutoUnmount(afterEach)
afterEach(() => vi.useRealTimers())

function render(allowed = true) {
  const Host = defineComponent({
    setup() {
      const button = ref<HTMLButtonElement | null>(null)
      const tip = useButtonTooltip(button, { when: () => allowed })
      return () => [
        // A render function takes listeners as onX props; templates bind `tip.events` with v-on.
        h('button', {
          ref: button,
          'aria-describedby': tip.describedby.value,
          onPointerenter: tip.events.pointerenter,
          onPointerleave: tip.events.pointerleave,
          onFocus: tip.events.focus,
          onBlur: tip.events.blur,
        }, 'Go'),
        h(ButtonTooltip, { id: tip.id, visible: tip.visible.value, position: tip.position.value }, () => 'Reason'),
      ]
    },
  })
  return mount(Host, { attachTo: document.body })
}
const tooltip = () => document.body.querySelector('[role="tooltip"]')

describe('useButtonTooltip', () => {
  it('opens on focus, links the button to the tooltip and closes on Escape', async () => {
    const w = render()
    const button = w.get('button')
    expect(button.attributes('aria-describedby')).toBeUndefined()
    await button.trigger('focus')
    expect(tooltip()?.textContent).toBe('Reason')
    expect(button.attributes('aria-describedby')).toBe(tooltip()!.id)
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))
    await w.vm.$nextTick()
    expect(tooltip()).toBeNull()
    expect(button.attributes('aria-describedby')).toBeUndefined()
  })

  it('opens after the pointer rests on the button for 300 ms and closes on blur', async () => {
    vi.useFakeTimers()
    const w = render()
    await w.get('button').trigger('pointerenter', { pointerType: 'mouse' })
    expect(tooltip()).toBeNull()
    await vi.advanceTimersByTimeAsync(300)
    expect(tooltip()).not.toBeNull()
    await w.get('button').trigger('blur')
    expect(tooltip()).toBeNull()
  })

  it('stays closed when `when` says there is nothing to show', async () => {
    const w = render(false)
    await w.get('button').trigger('focus')
    expect(tooltip()).toBeNull()
    expect(w.get('button').attributes('aria-describedby')).toBeUndefined()
  })
})
