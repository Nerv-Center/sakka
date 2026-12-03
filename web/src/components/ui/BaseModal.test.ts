import { afterEach, describe, it, expect } from 'vitest'
import { mount, config, enableAutoUnmount, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import BaseModal from './BaseModal.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]
enableAutoUnmount(afterEach)

function mountModal() {
  return mount(BaseModal, {
    attachTo: document.body,
    props: { title: 'Reduce protection?' },
    slots: { default: '<p>Review this change.</p>' },
    global: { stubs: { Teleport: true } },
  })
}

describe('BaseModal', () => {
  it('exposes a modal dialog named by its visible heading', () => {
    const w = mountModal()
    const dialog = w.get('[role="dialog"]')
    const heading = w.get('h2')

    expect(dialog.attributes('aria-modal')).toBe('true')
    expect(dialog.attributes('aria-labelledby')).toBe(heading.attributes('id'))
    expect(heading.text()).toBe('Reduce protection?')
    // A long title without spaces (a 64-character username) wraps.
    expect(heading.classes()).toEqual(expect.arrayContaining(['min-w-0', 'break-words']))
  })

  it('gives its icon-only close button an accessible name', () => {
    const w = mountModal()
    expect(w.get('button[aria-label]').attributes('aria-label')).toBe('Close')
  })

  it('preserves Escape dismissal', () => {
    const w = mountModal()
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    expect(w.emitted('close')).toHaveLength(1)
  })
})

describe('BaseModal keyboard lifecycle', () => {
  it('focuses the requested field, wraps Tab, and restores the opener', async () => {
    const opener = document.createElement('button')
    document.body.append(opener)
    opener.focus()
    const w = mount(BaseModal, {
      attachTo: document.body,
      props: { title: 'Rule', initialFocus: '#address' },
      slots: { default: '<input id="address">', footer: '<button id="save">Save</button>' },
    })
    await flushPromises()
    const dialog = document.querySelector('[role="dialog"]')!
    const address = dialog.querySelector<HTMLInputElement>('#address')!
    const close = dialog.querySelector<HTMLButtonElement>('button')!
    const save = dialog.querySelector<HTMLButtonElement>('#save')!
    expect(document.activeElement).toBe(address)
    save.focus()
    save.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true }))
    expect(document.activeElement).toBe(close)
    close.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', shiftKey: true, bubbles: true, cancelable: true }))
    expect(document.activeElement).toBe(save)
    w.unmount()
    expect(document.activeElement).toBe(opener)
    opener.remove()
  })

  it('does not dismiss a busy modal through Escape, backdrop, or its close button', async () => {
    const w = mount(BaseModal, {
      attachTo: document.body,
      props: { title: 'Saving', dismissible: false },
      global: { stubs: { Teleport: true } },
    })
    await flushPromises()
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    await w.get('[data-modal-backdrop]').trigger('mousedown')
    expect(w.get('button[aria-label="Close"]').attributes('disabled')).toBeDefined()
    expect(w.emitted('close')).toBeUndefined()
  })

  it('only dismisses the top dialog with Escape', async () => {
    const first = mount(BaseModal, { attachTo: document.body, props: { title: 'First' } })
    const second = mount(BaseModal, { attachTo: document.body, props: { title: 'Second' } })
    await flushPromises()
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    expect(first.emitted('close')).toBeUndefined()
    expect(second.emitted('close')).toHaveLength(1)
  })
})

it('honors autofocus fields in existing modal consumers', async () => {
  mount(BaseModal, {
    attachTo: document.body,
    props: { title: 'Preset' },
    slots: { default: '<input autofocus aria-label="Preset name">' },
  })
  await flushPromises()
  expect(document.activeElement).toBe(document.querySelector('input[autofocus]'))
})
