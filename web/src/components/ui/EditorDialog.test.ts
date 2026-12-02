import { afterEach, beforeEach, describe, it, expect, vi, type Mock } from 'vitest'
import { mount, config, enableAutoUnmount, DOMWrapper } from '@vue/test-utils'
import { toValue, type MaybeRefOrGetter, type Ref } from 'vue'
import { createI18n } from 'vue-i18n'
import type { DialogOptions } from 'mood-web'
import en from '@/i18n/locales/en.json'
import EditorDialog from './EditorDialog.vue'
import { fakeUseDialog } from '../../../test/fake-use-dialog'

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

function mountDialog(props: Record<string, unknown> = {}) {
  return mount(EditorDialog, {
    attachTo: document.body,
    props: { title: 'Test dialog', ...props },
    slots: { default: '<p>body</p>' },
  })
}

// EditorDialog teleports its <dialog> to <body>.
function dialog() {
  return new DOMWrapper(document.querySelector('dialog')!)
}

describe('EditorDialog', () => {
  it('renders its <dialog> at the end of <body>, out of the parent markup', () => {
    mountDialog()
    expect(document.querySelector('dialog')?.parentElement).toBe(document.body)
  })

  it('names its <dialog> by its title', () => {
    mountDialog()
    const title = dialog().get(`#${dialog().attributes('aria-labelledby')}`)
    expect(title.text()).toBe('Test dialog')
  })

  it('emits close from its named close button', async () => {
    const w = mountDialog()
    await dialog().get('button[aria-label="Close"]').trigger('click')
    expect(w.emitted('close')).toHaveLength(1)
  })

  it('attaches mood-web to its <dialog>, closing on Escape and backdrop as before', () => {
    const w = mountDialog()
    const { target, options } = dialogCall()

    expect(target.value).toBe(document.querySelector('dialog'))
    expect(options()).toMatchObject({ dismissible: true, closeOnBackdrop: true })
    options().onRequestClose?.('backdrop')
    expect(w.emitted('close')).toHaveLength(1)
  })

  it('reports a close made by the browser, but not its own unmount', () => {
    // A listener, since a wrapper forgets its emitted events on unmount.
    const onClose = vi.fn()
    const w = mountDialog({ onClose })
    dialogCall().options().onClose?.('escape')
    expect(onClose).toHaveBeenCalledTimes(1)
    w.unmount()
    expect(onClose).toHaveBeenCalledTimes(1)
    expect(open).not.toHaveBeenCalled()
  })

  it("lets keys reach page-level shortcuts such as the editor's Ctrl+S", () => {
    // The shortcuts that must not act behind a modal check isModalDialogOpen.
    const onKey = vi.fn()
    window.addEventListener('keydown', onKey)
    try {
      mountDialog()
      dialog().get('button[aria-label="Close"]').element
        .dispatchEvent(new KeyboardEvent('keydown', { key: 's', ctrlKey: true, bubbles: true }))
      expect(onKey).toHaveBeenCalledTimes(1)
    } finally {
      window.removeEventListener('keydown', onKey)
    }
  })

  it('keeps its lighter backdrop', () => {
    mountDialog()
    expect(dialog().classes()).toContain('backdrop:bg-black/15')
  })

  it('default sizes stay height-capped dialogs', () => {
    mountDialog({ size: 'lg' })
    // 5rem from the top and centred across: the global margin reset
    // removes the browser's margin:auto.
    expect(dialog().classes()).toEqual(expect.arrayContaining(['mt-20', 'mx-auto', 'mb-auto']))
    expect(dialog().classes()).toContain('max-h-[85vh]')
    expect(dialog().classes()).not.toContain('max-h-none')
  })

  it("size 'full' fills the viewport instead of capping height", () => {
    mountDialog({ size: 'full' })
    expect(dialog().classes()).toEqual(expect.arrayContaining(['m-4', 'w-auto', 'h-auto', 'max-w-none', 'max-h-none']))
    expect(dialog().classes()).not.toContain('max-h-[85vh]')
  })
})
