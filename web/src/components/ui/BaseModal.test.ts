import { afterEach, beforeEach, describe, it, expect, vi, type Mock } from 'vitest'
import { mount, config, enableAutoUnmount, DOMWrapper } from '@vue/test-utils'
import { toValue, type MaybeRefOrGetter, type Ref } from 'vue'
import { createI18n } from 'vue-i18n'
import type { DialogOptions } from 'mood-web'
import en from '@/i18n/locales/en.json'
import BaseModal from './BaseModal.vue'
import { fakeUseDialog } from '../../../test/fake-use-dialog'

// The dialog behaviour itself (focus trap, top-dialog Escape, focus return)
// is mood-web's and tested there in real browsers; these tests check what
// BaseModal hands it.
const useDialog = vi.hoisted(() => vi.fn())
vi.mock('mood-web/vue', () => ({ useDialog }))

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]
enableAutoUnmount(afterEach)

let open: Mock<() => void>
beforeEach(() => {
  useDialog.mockReset()
  open = vi.fn<() => void>()
  useDialog.mockImplementation(fakeUseDialog(open))
})

function dialogCall() {
  const call = useDialog.mock.calls.at(-1) as [Ref<HTMLDialogElement | null>, MaybeRefOrGetter<DialogOptions>]
  return { target: call[0], options: () => toValue(call[1]) }
}

function mountModal(props: Record<string, unknown> = {}) {
  return mount(BaseModal, {
    attachTo: document.body,
    props: { title: 'Reduce protection?', ...props },
    slots: { default: '<p>Review this change.</p>' },
  })
}

// BaseModal teleports its <dialog> to <body>.
function dialog() {
  return new DOMWrapper(document.querySelector('dialog')!)
}

describe('BaseModal', () => {
  it('renders its <dialog> at the end of <body>, out of the parent markup', () => {
    mountModal()
    expect(document.querySelector('dialog')?.parentElement).toBe(document.body)
  })

  it('centres its <dialog>, which the global margin reset would pin to the top left', () => {
    mountModal()
    expect(dialog().classes()).toContain('m-auto')
  })

  it('names its <dialog> by its visible heading', () => {
    mountModal()
    const heading = dialog().get('h2')

    expect(dialog().attributes('aria-labelledby')).toBe(heading.attributes('id'))
    expect(heading.text()).toBe('Reduce protection?')
  })

  it('gives its icon-only close button an accessible name', () => {
    mountModal()
    expect(dialog().get('button[aria-label]').attributes('aria-label')).toBe('Close')
  })

  it('attaches mood-web to its <dialog>, dismissible by Escape and backdrop', () => {
    mountModal({ initialFocus: '#address' })
    const { target, options } = dialogCall()

    expect(target.value).toBe(document.querySelector('dialog'))
    expect(options()).toMatchObject({ dismissible: true, closeOnBackdrop: true, initialFocus: '#address' })
  })

  it('passes no initialFocus when the prop is absent', () => {
    mountModal()
    expect(dialogCall().options().initialFocus).toBeUndefined()
  })

  it('emits close when mood-web requests a close', () => {
    const w = mountModal()
    dialogCall().options().onRequestClose?.('escape')
    expect(w.emitted('close')).toHaveLength(1)
  })

  it('emits close from its close button', async () => {
    const w = mountModal()
    await dialog().get('button[aria-label="Close"]').trigger('click')
    expect(w.emitted('close')).toHaveLength(1)
  })

  it('does not dismiss a busy modal through Escape, backdrop, or its close button', async () => {
    const w = mountModal({ dismissible: false })
    const { options } = dialogCall()

    // mood-web reads these once, when attaching, so they stay open and the
    // component decides from the current prop.
    expect(options()).toMatchObject({ dismissible: true, closeOnBackdrop: true })
    options().onRequestClose?.('escape')
    options().onRequestClose?.('backdrop')
    const close = dialog().get('button[aria-label="Close"]')
    expect(close.attributes('disabled')).toBeDefined()
    await close.trigger('click')
    expect(w.emitted('close')).toBeUndefined()
  })

  it('dismisses through Escape and backdrop once a busy modal turns idle', async () => {
    const w = mountModal({ dismissible: false })
    await w.setProps({ dismissible: true })
    const { options } = dialogCall()
    expect(options()).toMatchObject({ dismissible: true, closeOnBackdrop: true })
    options().onRequestClose?.('backdrop')
    options().onRequestClose?.('escape')
    expect(w.emitted('close')).toHaveLength(2)
  })

  it('stops dismissing once it turns busy after opening', async () => {
    // mood-web reads dismissible when attaching, so a modal that turns busy
    // while open must refuse the close request itself.
    const w = mountModal()
    await w.setProps({ dismissible: false })
    dialogCall().options().onRequestClose?.('escape')
    expect(w.emitted('close')).toBeUndefined()
  })
})

describe('BaseModal closed by the browser', () => {
  // Chromium closes even a non-dismissible dialog on a second Escape with no
  // user activation in between; the component is still mounted then.
  it('opens a non-dismissible modal again', () => {
    const w = mountModal({ dismissible: false })
    dialogCall().options().onClose?.('escape')
    expect(open).toHaveBeenCalledTimes(1)
    expect(w.emitted('close')).toBeUndefined()
  })

  it('reports a dismissible modal as closed', () => {
    const w = mountModal()
    dialogCall().options().onClose?.('escape')
    expect(w.emitted('close')).toHaveLength(1)
    expect(open).not.toHaveBeenCalled()
  })

  it('neither reopens nor emits when it closes because it unmounts', () => {
    // Listeners, since a wrapper forgets its emitted events on unmount.
    const onClose = vi.fn()
    const busy = mountModal({ dismissible: false, onClose })
    const idle = mountModal({ onClose })
    busy.unmount()
    idle.unmount()
    expect(open).not.toHaveBeenCalled()
    expect(onClose).not.toHaveBeenCalled()
  })
})
