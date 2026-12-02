import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, enableAutoUnmount, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import SearchPalette from './SearchPalette.vue'
import type { ShellSearchItem } from './shell-search'
import { dialogCall, fakeUseDialog } from '../../test/fake-use-dialog'

// Focus, Escape, the backdrop and focus return are mood-web's, tested there
// in real browsers.
const useDialog = vi.hoisted(() => vi.fn())
vi.mock('mood-web/vue', () => ({ useDialog }))
beforeEach(() => { useDialog.mockReset(); useDialog.mockImplementation(fakeUseDialog(vi.fn())) })
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]
enableAutoUnmount(afterEach)

const items: ShellSearchItem[] = [
  { id: 'space:example', kind: 'space', label: 'Example', location: 'Spaces', path: '/s/example', scope: 'instance' },
]
const context = { level: 'global', domain: 'manage', view: 'pages', group: 'across spaces' } as const

function fixture(props: Record<string, unknown> = {}) {
  return mount(SearchPalette, { attachTo: document.body, props: { items, context, ...props } })
}

describe.each([
  ['launcher', {}],
  ['space picker', { title: 'Spaces' }],
])('SearchPalette as a %s', (_name, props) => {
  it('attaches mood-web to its <dialog>, closed by Escape and the backdrop, focus in the search field', () => {
    const wrapper = fixture(props)
    const { target, options } = dialogCall(useDialog)
    expect(target.value).toBe(wrapper.get('dialog').element)
    expect(options()).toMatchObject({ dismissible: true, closeOnBackdrop: true, initialFocus: wrapper.get('[data-testid="kanri-launcher-input"]').element })
  })

  it('closes from Escape, the backdrop and its close button', async () => {
    const wrapper = fixture(props)
    dialogCall(useDialog).options().onRequestClose?.('escape')
    dialogCall(useDialog).options().onRequestClose?.('backdrop')
    await wrapper.get('button[aria-label="Close"]').trigger('click')
    expect(wrapper.emitted('close')).toHaveLength(3)
  })

  it('reports a close the browser made on its own, but not the close of unmounting', () => {
    const onClose = vi.fn()
    const wrapper = fixture({ ...props, onClose })
    dialogCall(useDialog).options().onClose?.('escape')
    expect(onClose).toHaveBeenCalledTimes(1)
    wrapper.unmount()
    expect(onClose).toHaveBeenCalledTimes(1)
  })

  it('leaves Tab to the browser', async () => {
    const wrapper = fixture(props)
    const close = wrapper.get('button[aria-label="Close"]')
    const tab = new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true })
    close.element.dispatchEvent(tab)
    expect(tab.defaultPrevented).toBe(false)
  })
})
