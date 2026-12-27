import { afterEach, beforeEach, describe, it, expect, vi } from 'vitest'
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

beforeEach(() => {
  useDialog.mockReset()
  useDialog.mockImplementation(fakeUseDialog(vi.fn()))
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
    // A long title without spaces (a 64-character username) wraps.
    expect(heading.classes()).toEqual(expect.arrayContaining(['min-w-0', 'break-words']))
  })

  it('gives its icon-only close button an accessible name', () => {
    mountModal()
    expect(dialog().get('button[aria-label]').attributes('aria-label')).toBe('Close')
  })

  it('attaches mood-web to its <dialog>, dismissible by Escape and backdrop', () => {
    mountModal({ initialFocus: '#address' })
    const { target, options } = dialogCall()

    expect(target.value).toBe(document.querySelector('dialog'))
    expect(options()).toMatchObject({ dismissible: true, initialFocus: '#address' })
    expect(options().closeOnBackdrop).not.toBe(false)
  })

  it('passes no initialFocus when the prop is absent', () => {
    mountModal()
    expect(dialogCall().options().initialFocus).toBeUndefined()
  })

  it('hands mood-web the element to focus when the opener is gone', () => {
    const fallbackFocus = () => document.body
    mountModal({ fallbackFocus })
    expect(dialogCall().options().fallbackFocus).toBe(fallbackFocus)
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

  it('tells mood-web a busy modal is not dismissible and disables its close button', async () => {
    const w = mountModal({ dismissible: false })
    expect(dialogCall().options().dismissible).toBe(false)
    const close = dialog().get('button[aria-label="Close"]')
    expect(close.attributes('disabled')).toBeDefined()
    await close.trigger('click')
    expect(w.emitted('close')).toBeUndefined()
  })

  // mood-web reads its options through the getter each time it uses one, so
  // the getter must give the current prop: read it after each change.
  it('follows dismissible when a busy modal turns idle and back', async () => {
    const w = mountModal({ dismissible: false })
    const { options } = dialogCall()
    expect(options().dismissible).toBe(false)
    await w.setProps({ dismissible: true })
    expect(options().dismissible).toBe(true)
    await w.setProps({ dismissible: false })
    expect(options().dismissible).toBe(false)
  })

  // mood-web keeps a non-dismissible dialog open through the close the
  // browser forces on a second Escape, and its Vue adapter does not report
  // the close that unmounting causes.
  it('leaves forced closes and unmounting to mood-web', () => {
    mountModal({ dismissible: false })
    expect(dialogCall().options().onClose).toBeUndefined()
  })
})
