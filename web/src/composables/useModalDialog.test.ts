import { afterEach, describe, expect, it, vi } from 'vitest'
import { defineComponent, h, nextTick, ref } from 'vue'
import { enableAutoUnmount, mount } from '@vue/test-utils'
import { useModalDialog } from './useModalDialog'
import { dialogCall, fakeUseDialog } from '../../test/fake-use-dialog'

const useDialog = vi.hoisted(() => vi.fn())
vi.mock('mood-web/vue', () => ({ useDialog }))
enableAutoUnmount(afterEach)

function mountHost(close: () => void) {
  const dismissible = ref(true)
  const host = mount(defineComponent({
    setup() {
      const dialog = ref<HTMLDialogElement | null>(null)
      useModalDialog(dialog, close, () => ({ dismissible: dismissible.value, closeOnBackdrop: false }))
      return () => h('dialog', { ref: dialog })
    },
  }))
  return { host, dismissible }
}

describe('useModalDialog', () => {
  it('reports Escape and backdrop requests through close', () => {
    useDialog.mockImplementation(fakeUseDialog(vi.fn()))
    const close = vi.fn()
    mountHost(close)
    dialogCall(useDialog).options().onRequestClose?.('escape')
    dialogCall(useDialog).options().onRequestClose?.('backdrop')
    expect(close).toHaveBeenCalledTimes(2)
  })

  // mood-web keeps a dialog open through the close the browser forces on a
  // second Escape (onRequestClose has run by then), and its Vue adapter
  // reports nothing when the component unmounts; no onClose is needed.
  it('leaves forced closes and unmounting to mood-web', () => {
    useDialog.mockImplementation(fakeUseDialog(vi.fn()))
    mountHost(vi.fn())
    expect(dialogCall(useDialog).options().onClose).toBeUndefined()
  })

  it("passes the caller's options as they are when mood-web reads them", async () => {
    useDialog.mockImplementation(fakeUseDialog(vi.fn()))
    const { dismissible } = mountHost(vi.fn())
    const { options } = dialogCall(useDialog)
    expect(options()).toMatchObject({ dismissible: true, closeOnBackdrop: false })
    dismissible.value = false
    await nextTick()
    expect(options().dismissible).toBe(false)
  })
})
