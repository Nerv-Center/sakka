import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { mount, flushPromises, enableAutoUnmount, DOMWrapper } from '@vue/test-utils'
import AnchoredPanel from './AnchoredPanel.vue'
import { fakeUsePopover, popoverCall } from '../../../test/fake-use-popover'

// Opening, light dismiss, Escape, focus return and placement are mood-web's
// usePopover, tested there in real browsers; these tests check what
// AnchoredPanel hands it and the item keys it keeps.
const usePopover = vi.hoisted(() => vi.fn())
vi.mock('mood-web/vue', () => ({ usePopover }))

enableAutoUnmount(afterEach)
beforeEach(() => {
  usePopover.mockReset()
  usePopover.mockImplementation(fakeUsePopover())
})

function mountPanel(props: Record<string, unknown> = {}, items = '<button>First</button><button>Second</button><button>Third</button>') {
  return mount({ components: { AnchoredPanel }, props: ['extra'], template: `<div class="host"><AnchoredPanel label="Actions" v-bind="extra"><template #trigger>Open</template><template #default="{ close }">${items}<button class="closer" @click="close()">Done</button></template></AnchoredPanel></div>` },
    { attachTo: document.body, props: { extra: props } })
}

describe('AnchoredPanel', () => {
  it('hands mood-web its panel and trigger, below the trigger end, focusing the first item', () => {
    const w = mountPanel()
    const call = popoverCall(usePopover)
    expect(call.trigger.value).toBe(w.get('button.anchored-trigger').element)
    expect(call.panel.value).toBe(w.get('[role="dialog"]').element)
    expect(call.options()).toMatchObject({ placement: 'bottom-end', initialFocus: 'first' })
  })

  it('lines the panel up with the trigger start when asked', () => {
    mountPanel({ align: 'start' })
    expect(popoverCall(usePopover).options().placement).toBe('bottom-start')
  })

  it('renders the panel in place next to its trigger, so it works inside a modal dialog', () => {
    const w = mountPanel()
    const panel = w.get('[role="dialog"]')
    expect(panel.element.parentElement).toBe(w.get('.host').element)
    expect(panel.attributes('aria-label')).toBe('Actions')
    expect(w.get('button.anchored-trigger').attributes('aria-controls')).toBeUndefined()
  })

  it('renders its items only once opened, afresh on each open', async () => {
    const w = mountPanel()
    expect(w.find('[role="dialog"] button').exists()).toBe(false)
    popoverCall(usePopover).controller().open()
    await flushPromises()
    const first = w.get('[role="dialog"] button').element
    popoverCall(usePopover).controller().close()
    await flushPromises()
    popoverCall(usePopover).controller().open()
    await flushPromises()
    expect(w.get('[role="dialog"] button').element).not.toBe(first)
  })

  it('closes through mood-web from the close slot prop', async () => {
    const w = mountPanel()
    const controller = popoverCall(usePopover).controller()
    controller.open()
    await flushPromises()
    await w.get('.closer').trigger('click')
    expect(controller.isOpen).toBe(false)
  })

  it('opens from ArrowDown on the closed trigger', async () => {
    const w = mountPanel()
    await w.get('button.anchored-trigger').trigger('keydown', { key: 'ArrowDown' })
    expect(popoverCall(usePopover).controller().isOpen).toBe(true)
  })

  it('moves focus between items with the arrow keys, Home and End', async () => {
    const w = mountPanel()
    popoverCall(usePopover).controller().open()
    await flushPromises()
    const buttons = w.get('[role="dialog"]').findAll('button').map(b => b.element)
    buttons[0]!.focus()
    const press = (key: string) => new DOMWrapper(document.activeElement!).trigger('keydown', { key })
    await press('ArrowDown')
    expect(document.activeElement).toBe(buttons[1])
    await press('End')
    expect(document.activeElement).toBe(buttons[3])
    await press('ArrowDown')
    expect(document.activeElement).toBe(buttons[0])
    await press('ArrowUp')
    expect(document.activeElement).toBe(buttons[3])
    await press('Home')
    expect(document.activeElement).toBe(buttons[0])
  })

  it('keeps Escape from the page around it but leaves it to the browser, which closes the popover', async () => {
    const w = mountPanel()
    popoverCall(usePopover).controller().open()
    await flushPromises()
    const outer = vi.fn()
    w.get('.host').element.addEventListener('keydown', outer)
    const escape = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })
    w.get('[role="dialog"] button').element.dispatchEvent(escape)
    expect(outer).not.toHaveBeenCalled()
    expect(escape.defaultPrevented).toBe(false)
  })
})
