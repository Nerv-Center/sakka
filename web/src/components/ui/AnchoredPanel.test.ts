import { afterEach, describe, expect, it } from 'vitest'
import { mount, flushPromises, enableAutoUnmount } from '@vue/test-utils'
import AnchoredPanel from './AnchoredPanel.vue'
enableAutoUnmount(afterEach)

describe('AnchoredPanel', () => {
  it('places the popup outside clipped ancestors and returns focus on Escape', async () => {
    const w = mount(AnchoredPanel, { attachTo: document.body, props: { label: 'Actions' }, slots: { trigger: 'Open', default: '<button>First</button><button>Second</button>' } })
    await w.get('button').trigger('click')
    await flushPromises()
    const panel = document.querySelector<HTMLElement>('[role="dialog"]')!
    expect(panel.parentElement).toBe(document.body)
    const buttons = panel.querySelectorAll('button')
    expect(document.activeElement).toBe(buttons[0])
    buttons[0]!.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true }))
    expect(document.activeElement).toBe(buttons[1])
    buttons[1]!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))
    await flushPromises()
    expect(document.querySelector('[role="dialog"]')).toBeNull()
    expect(document.activeElement).toBe(w.get('button').element)
  })
  it('keeps an inline panel next to its trigger, inside a modal dialog whose outside is inert', async () => {
    const w = mount({ components: { AnchoredPanel }, template: '<div class="host"><AnchoredPanel label="More" inline><template #trigger>Open</template><button>First</button></AnchoredPanel></div>' }, { attachTo: document.body })
    await w.get('button').trigger('click')
    await flushPromises()
    expect(document.querySelector('[role="dialog"]')!.parentElement).toBe(w.get('.host').element)
  })
  it('dismisses on outside interaction and releases listeners after unmount', async () => {
    const w = mount(AnchoredPanel, { attachTo: document.body, props: { label: 'Actions' }, slots: { trigger: 'Open', default: '<button>First</button>' } })
    await w.get('button').trigger('click')
    await flushPromises()
    document.body.dispatchEvent(new Event('pointerdown', { bubbles: true }))
    await flushPromises()
    expect(document.querySelector('[role="dialog"]')).toBeNull()
    await w.get('button').trigger('click')
    await flushPromises()
    w.unmount()
    window.dispatchEvent(new Event('resize'))
    expect(document.querySelector('[role="dialog"]')).toBeNull()
  })
  it('names a bare trigger by its own text and lines the panel up with its start', async () => {
    const w = mount(AnchoredPanel, { attachTo: document.body, props: { label: 'Publication status', bare: true, align: 'start' }, slots: { trigger: 'Published', default: '<p>Live</p>' } })
    const trigger = w.get('button')
    expect(trigger.attributes('aria-label')).toBeUndefined()
    expect(trigger.attributes('title')).toBe('Publication status')
    trigger.element.getBoundingClientRect = () => ({ left: 120, right: 200, top: 10, bottom: 40, width: 80, height: 30, x: 120, y: 10, toJSON() {} })
    await trigger.trigger('click')
    await flushPromises()
    const panel = document.querySelector<HTMLElement>('[role="dialog"]')!
    expect(panel.getAttribute('aria-label')).toBe('Publication status')
    expect(panel.style.left).toBe('120px')
  })
})
