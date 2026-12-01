import { beforeEach, describe, it, expect, vi } from 'vitest'
import { mount, config } from '@vue/test-utils'
import { toValue, type MaybeRefOrGetter, type Ref } from 'vue'
import { createI18n } from 'vue-i18n'
import type { DialogOptions } from 'mood-web'
import en from '@/i18n/locales/en.json'
import EditorDialog from './EditorDialog.vue'

const useDialog = vi.hoisted(() => vi.fn())
vi.mock('mood-web/vue', () => ({ useDialog }))

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

beforeEach(() => useDialog.mockReset())

function dialogCall() {
  const call = useDialog.mock.calls.at(-1) as [Ref<HTMLDialogElement | null>, MaybeRefOrGetter<DialogOptions>]
  return { target: call[0], options: () => toValue(call[1]) }
}

function mountDialog(props: Record<string, unknown> = {}) {
  return mount(EditorDialog, {
    props: { title: 'Test dialog', ...props },
    slots: { default: '<p>body</p>' },
  })
}

describe('EditorDialog', () => {
  it('renders a <dialog> named by its title', () => {
    const w = mountDialog()
    const dialog = w.get('dialog')
    const title = w.get(`#${dialog.attributes('aria-labelledby')}`)
    expect(title.text()).toBe('Test dialog')
  })

  it('emits close from its named close button', async () => {
    const w = mountDialog()
    const close = w.get('button[aria-label="Close"]')
    await close.trigger('click')
    expect(w.emitted('close')).toHaveLength(1)
  })

  it('attaches mood-web to its <dialog>, closing on Escape and backdrop as before', () => {
    const w = mountDialog()
    const { target, options } = dialogCall()

    expect(target.value).toBe(w.get('dialog').element)
    expect(options()).toMatchObject({ dismissible: true, closeOnBackdrop: true })
    options().onRequestClose?.('backdrop')
    expect(w.emitted('close')).toHaveLength(1)
  })

  it('default sizes stay height-capped dialogs', () => {
    const w = mountDialog({ size: 'lg' })
    const panel = w.get('dialog')
    expect(panel.classes()).toContain('max-h-[85vh]')
    expect(panel.classes()).not.toContain('max-h-none')
  })

  it("size 'full' fills the viewport instead of capping height", () => {
    const w = mountDialog({ size: 'full' })
    const panel = w.get('dialog')
    expect(panel.classes()).toEqual(expect.arrayContaining(['m-4', 'w-auto', 'h-auto', 'max-w-none', 'max-h-none']))
    expect(panel.classes()).not.toContain('max-h-[85vh]')
  })
})
