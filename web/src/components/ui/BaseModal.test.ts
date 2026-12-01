import { afterEach, beforeEach, describe, it, expect, vi } from 'vitest'
import { mount, config, enableAutoUnmount } from '@vue/test-utils'
import { toValue, type MaybeRefOrGetter, type Ref } from 'vue'
import { createI18n } from 'vue-i18n'
import type { DialogOptions } from 'mood-web'
import en from '@/i18n/locales/en.json'
import BaseModal from './BaseModal.vue'

// The dialog behaviour itself (focus trap, top-dialog Escape, focus return)
// is mood-web's and tested there in real browsers; these tests check what
// BaseModal hands it.
const useDialog = vi.hoisted(() => vi.fn())
vi.mock('mood-web/vue', () => ({ useDialog }))

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]
enableAutoUnmount(afterEach)

beforeEach(() => useDialog.mockReset())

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

describe('BaseModal', () => {
  it('renders a <dialog> in place, named by its visible heading', () => {
    const w = mountModal()
    const dialog = w.get('dialog')
    const heading = w.get('h2')

    expect(dialog.attributes('aria-labelledby')).toBe(heading.attributes('id'))
    expect(heading.text()).toBe('Reduce protection?')
  })

  it('gives its icon-only close button an accessible name', () => {
    const w = mountModal()
    expect(w.get('button[aria-label]').attributes('aria-label')).toBe('Close')
  })

  it('attaches mood-web to its <dialog>, dismissible by Escape and backdrop', () => {
    const w = mountModal({ initialFocus: '#address' })
    const { target, options } = dialogCall()

    expect(target.value).toBe(w.get('dialog').element)
    expect(options()).toMatchObject({ dismissible: true, closeOnBackdrop: true, initialFocus: '#address' })
  })

  it('leaves initial focus to the browser, which honours autofocus fields', () => {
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
    await w.get('button[aria-label="Close"]').trigger('click')
    expect(w.emitted('close')).toHaveLength(1)
  })

  it('does not dismiss a busy modal through Escape, backdrop, or its close button', async () => {
    const w = mountModal({ dismissible: false })
    const { options } = dialogCall()

    expect(options()).toMatchObject({ dismissible: false, closeOnBackdrop: false })
    options().onRequestClose?.('escape')
    options().onRequestClose?.('backdrop')
    const close = w.get('button[aria-label="Close"]')
    expect(close.attributes('disabled')).toBeDefined()
    await close.trigger('click')
    expect(w.emitted('close')).toBeUndefined()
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
