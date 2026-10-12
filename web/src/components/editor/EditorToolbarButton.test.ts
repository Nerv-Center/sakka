import { afterEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import EditorToolbarButton from './EditorToolbarButton.vue'

const i18n = createI18n({ legacy: false, locale: 'en', messages: { en } })
enableAutoUnmount(afterEach)
afterEach(() => vi.useRealTimers())

function render() {
  return mount(EditorToolbarButton, {
    attachTo: document.body,
    props: { label: 'Code block', group: 'Insert', icon: 'i-carbon-code-block' },
    global: { plugins: [i18n] },
  })
}

describe('EditorToolbarButton', () => {
  it('allows the pointer to reach the hint and dismisses it after leaving', async () => {
    vi.useFakeTimers()
    const w = render()
    await w.get('button').trigger('pointerenter', { pointerType: 'mouse' })
    expect(document.body.querySelector('[role="tooltip"]')).toBeNull()
    await vi.advanceTimersByTimeAsync(300)
    expect(document.body.querySelector('[role="tooltip"]')?.textContent).toBe('Insert: Code block')
    await w.get('button').trigger('pointerleave')
    document.body.querySelector('[role="tooltip"]')!.dispatchEvent(new PointerEvent('pointerenter'))
    await vi.advanceTimersByTimeAsync(150)
    expect(document.body.querySelector('[role="tooltip"]')).not.toBeNull()
    document.body.querySelector('[role="tooltip"]')!.dispatchEvent(new PointerEvent('pointerleave'))
    await vi.advanceTimersByTimeAsync(100)
    expect(document.body.querySelector('[role="tooltip"]')).toBeNull()
  })

  it('does not leave a delayed hint behind when the toolbar is removed', async () => {
    vi.useFakeTimers()
    const w = render()
    await w.get('button').trigger('pointerenter', { pointerType: 'mouse' })
    w.unmount()
    await vi.advanceTimersByTimeAsync(300)
    expect(document.body.querySelector('[role="tooltip"]')).toBeNull()
  })
})
