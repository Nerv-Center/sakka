import { beforeEach, describe, it, expect, vi } from 'vitest'
import { mount, config } from '@vue/test-utils'
import { toValue, type MaybeRefOrGetter } from 'vue'
import { createI18n } from 'vue-i18n'
import type { DialogOptions } from 'mood-web'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]
import ConfirmModal from './ConfirmModal.vue'
import { fakeUseDialog } from '../../../test/fake-use-dialog'

const useDialog = vi.hoisted(() => vi.fn())
vi.mock('mood-web/vue', () => ({ useDialog }))

beforeEach(() => {
  useDialog.mockReset()
  useDialog.mockImplementation(fakeUseDialog(vi.fn()))
})

function dialogOptions() {
  return toValue(useDialog.mock.calls.at(-1)![1] as MaybeRefOrGetter<DialogOptions>)
}

// BaseModal teleports its <dialog> to <body>; the stub keeps it in the
// wrapper's own tree, reachable through w.get.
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

  it('shows an error inside the dialog, and Dismiss asks to clear it', async () => {
    const w = mountModal({ error: 'Gateway Timeout' })
    expect(w.text()).toContain('Gateway Timeout')
    expect(w.get('[role="alert"]').text()).toContain('Gateway Timeout')
    await w.get('.error-banner-dismiss').trigger('click')
    expect(w.emitted('dismissError')).toHaveLength(1)
  })

  it('shows no error banner without an error', () => {
    expect(mountModal({}).find('.error-banner-dismiss').exists()).toBe(false)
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

  it('Escape or a backdrop click on the underlying BaseModal emits cancel', () => {
    const w = mountModal({})
    expect(dialogOptions()).toMatchObject({ dismissible: true })
    dialogOptions().onRequestClose?.('escape')
    dialogOptions().onRequestClose?.('backdrop')
    expect(w.emitted('cancel')).toHaveLength(2)
    expect(w.emitted('close')).toBeFalsy()
  })

  it('hands mood-web the element to focus when the opener is gone', () => {
    const fallbackFocus = () => document.body
    mountModal({ fallbackFocus })
    expect(dialogOptions().fallbackFocus).toBe(fallbackFocus)
  })

  it.each([false, true])('keeps focus inside after Dismiss until close (loading=%s)', async (loading) => {
    const real = await vi.importActual<typeof import('mood-web/vue')>('mood-web/vue')
    useDialog.mockImplementationOnce(real.useDialog)
    const opener = document.createElement('button')
    const fallback = document.createElement('button')
    document.body.append(opener, fallback)
    opener.focus()
    const w = mount(ConfirmModal, {
      props: { title: 'Remove?', error: 'Gateway Timeout', fallbackFocus: () => fallback },
    })
    try {
      const dialog = document.querySelector('dialog')!
      const dismiss = dialog.querySelector<HTMLButtonElement>('.error-banner-dismiss')!
      dismiss.focus()
      expect(document.activeElement).toBe(dismiss)
      dismiss.click()
      expect(w.emitted('dismissError')).toHaveLength(1)
      await w.setProps({ error: undefined, loading })
      expect(dialog.querySelector('[role="alert"]')).toBeNull()
      expect(dialog.open).toBe(true)
      expect(w.emitted('cancel')).toBeUndefined()
      const cancel = dialog.querySelector('[data-testid="confirm-modal-cancel"]')
      expect(document.activeElement).toBe(loading ? dialog : cancel)

      opener.remove()
      dialog.dispatchEvent(new Event('cancel', { cancelable: true }))
      expect(w.emitted('cancel')).toHaveLength(1)
      w.unmount()
      expect(document.activeElement).toBe(fallback)
    } finally {
      if (w.exists()) w.unmount()
      opener.remove()
      fallback.remove()
    }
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

  it('shows one paragraph for each of its details, after the message', () => {
    const w = mountModal({ message: 'First.', details: ['Second.', 'Third.'] })
    expect(w.findAll('p').map(p => p.text())).toEqual(['First.', 'Second.', 'Third.'])
  })

  it('puts the subject before the details, its name as code and its label as text', () => {
    const w = mountModal({ message: undefined, subject: { name: 'wasabi', label: 'S3 storage' }, details: ['Only this.'] })
    const subject = w.get('[data-testid="confirm-modal-subject"]')
    expect(subject.get('code').text()).toBe('wasabi')
    expect(subject.get('code').classes()).toEqual(expect.arrayContaining(['font-mono', '[overflow-wrap:anywhere]']))
    expect(subject.get('span').text()).toBe('S3 storage')
    expect(subject.element.nextElementSibling!.textContent).toBe('Only this.')
  })

  it('shows no subject line without a subject and no label without one', () => {
    expect(mountModal({}).find('[data-testid="confirm-modal-subject"]').exists()).toBe(false)
    expect(mountModal({ subject: { name: 'wasabi' } }).find('[data-testid="confirm-modal-subject"] span').exists()).toBe(false)
  })

  it('needs no message when it has details', () => {
    const w = mountModal({ message: undefined, details: ['Only this.'] })
    expect(w.findAll('p').map(p => p.text())).toEqual(['Only this.'])
  })
})
