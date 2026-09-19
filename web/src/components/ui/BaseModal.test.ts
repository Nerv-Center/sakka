import { afterEach, describe, it, expect } from 'vitest'
import { mount, config, enableAutoUnmount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import BaseModal from './BaseModal.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]
enableAutoUnmount(afterEach)

function mountModal() {
  return mount(BaseModal, {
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
