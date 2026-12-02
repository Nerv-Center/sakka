import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, mount } from '@vue/test-utils'
import ManagedEditorDialog from './ManagedEditorDialog.vue'
import { dialogCall, fakeUseDialog } from '../../../test/fake-use-dialog'

// Focus, Escape and focus return are mood-web's, tested there in real browsers.
const useDialog = vi.hoisted(() => vi.fn())
vi.mock('mood-web/vue', () => ({ useDialog }))
beforeEach(() => { useDialog.mockReset(); useDialog.mockImplementation(fakeUseDialog(vi.fn())) })
enableAutoUnmount(afterEach)

function fixture(props: Record<string, unknown> = {}) {
  return mount(ManagedEditorDialog, {
    attachTo: document.body,
    props: { title: 'Versions', closeLabel: 'Close versions', ...props },
    slots: { default: '<p>Pick a version.</p><select aria-label="Version"></select>' },
  })
}

describe('managed editor dialog', () => {
  it('names its <dialog> by its heading', () => {
    const wrapper = fixture()
    expect(wrapper.get('dialog').attributes('aria-labelledby')).toBe(wrapper.get('h2').attributes('id'))
    expect(wrapper.get('h2').text()).toBe('Versions')
  })

  it('attaches mood-web to its <dialog>, closed by Escape but not the backdrop, focus on the first control', () => {
    const wrapper = fixture()
    const { target, options } = dialogCall(useDialog)
    expect(target.value).toBe(wrapper.get('dialog').element)
    expect(options()).toMatchObject({ dismissible: true, closeOnBackdrop: false, initialFocus: 'input,select,textarea,button' })
  })

  it('closes from Escape and its close button', async () => {
    const wrapper = fixture()
    dialogCall(useDialog).options().onRequestClose?.('escape')
    await wrapper.get('button[aria-label="Close versions"]').trigger('click')
    expect(wrapper.emitted('close')).toHaveLength(2)
  })

  it('reports a close the browser made on its own, but not the close of unmounting', () => {
    const onClose = vi.fn()
    const wrapper = fixture({ onClose })
    dialogCall(useDialog).options().onClose?.('escape')
    expect(onClose).toHaveBeenCalledTimes(1)
    wrapper.unmount()
    expect(onClose).toHaveBeenCalledTimes(1)
  })
})
