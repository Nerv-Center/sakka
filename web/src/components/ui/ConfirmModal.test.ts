import { describe, it, expect } from 'vitest'
import { mount, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]
import ConfirmModal from './ConfirmModal.vue'

// BaseModal renders via <Teleport to="body">; stub it out so the teleported
// content stays in the wrapper's own tree and is reachable via w.find/get
// (see EditorDialog.test.ts for the same pattern).
function mountModal(props: Record<string, unknown>) {
  return mount(ConfirmModal, {
    props: { title: 't', message: 'm', ...props },
    global: { stubs: { Teleport: true } },
  })
}

describe('ConfirmModal', () => {
  it('variant="primary" renders a btn-primary confirm button', () => {
    const w = mountModal({ variant: 'primary' })
    const confirmBtn = w.get('[data-testid="confirm-modal-confirm"]')
    expect(confirmBtn.classes()).toContain('btn-primary')
    expect(confirmBtn.classes()).not.toContain('btn-danger')
  })

  it('defaults to the danger variant when unset', () => {
    const w = mountModal({})
    const confirmBtn = w.get('[data-testid="confirm-modal-confirm"]')
    expect(confirmBtn.classes()).toContain('btn-danger')
    expect(confirmBtn.classes()).not.toContain('btn-primary')
  })

  it('clicking the cancel button emits cancel (not close)', async () => {
    const w = mountModal({})
    await w.get('[data-testid="confirm-modal-cancel"]').trigger('click')
    expect(w.emitted('cancel')).toHaveLength(1)
    expect(w.emitted('close')).toBeFalsy()
  })

  it('clicking the confirm button emits confirm', async () => {
    const w = mountModal({})
    await w.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    expect(w.emitted('confirm')).toHaveLength(1)
  })

  it('dismissing the underlying BaseModal (its own header close icon) also emits cancel, not close', async () => {
    const w = mountModal({})
    // BaseModal's header close button has no testid of its own; it's the
    // only element carrying its icon class, and a click bubbles up to
    // BaseModal's `@click="emit('close')"` handler same as a real click.
    await w.get('.i-carbon-close').trigger('click')
    expect(w.emitted('cancel')).toHaveLength(1)
    expect(w.emitted('close')).toBeFalsy()
  })

  it('disables both buttons and shows a generic progress label while loading', () => {
    const w = mountModal({ loading: true })
    expect(w.get('[data-testid="confirm-modal-cancel"]').attributes('disabled')).toBeDefined()
    const confirmBtn = w.get('[data-testid="confirm-modal-confirm"]')
    expect(confirmBtn.attributes('disabled')).toBeDefined()
    expect(confirmBtn.text()).toBe('Loading...')
  })

  it('cancelLabel overrides the default cancel text, which stays the global one', () => {
    expect(mountModal({}).get('[data-testid="confirm-modal-cancel"]').text()).toBe('Cancel')
    expect(mountModal({ cancelLabel: 'Keep it' }).get('[data-testid="confirm-modal-cancel"]').text()).toBe('Keep it')
  })

  it('confirmLabel overrides the default confirm text', () => {
    const w = mountModal({ confirmLabel: 'Remove' })
    expect(w.get('[data-testid="confirm-modal-confirm"]').text()).toBe('Remove')
  })
})
