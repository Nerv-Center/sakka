import { afterEach, describe, expect, it, vi } from 'vitest'
import { mount, config, enableAutoUnmount, flushPromises } from '@vue/test-utils'
import { ref } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import NewPostModal from './NewPostModal.vue'

vi.mock('mood-web/vue', () => ({ useDialog: () => ({ controller: ref(null) }) }))
vi.mock('@/composables/useAuth', () => ({ useAuth: () => ({ isAdmin: ref(true) }) }))
vi.mock('@/api/client', () => ({
  listSpaces: vi.fn(async () => [{ slug: 'example', name: 'Example' }]),
  listCategories: vi.fn(async () => [{ slug: 'general', name: 'General' }]),
  createCategory: vi.fn(),
}))

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]
enableAutoUnmount(afterEach)

describe('NewPostModal new category field', () => {
  it('drops the field on Escape and keeps the modal open', async () => {
    const w = mount(NewPostModal, { attachTo: document.body, global: { stubs: { RouterLink: true } } })
    await flushPromises()
    document.querySelector<HTMLButtonElement>('button[title="New category"]')!.click()
    await flushPromises()
    const input = document.querySelector<HTMLInputElement>('input[placeholder="Category name..."]')!
    input.value = 'drafts'
    input.dispatchEvent(new Event('input'))

    const escape = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })
    input.dispatchEvent(escape)
    await flushPromises()

    // A modal <dialog> closes on an Escape keydown that is not prevented.
    expect(escape.defaultPrevented).toBe(true)
    expect(document.querySelector('input[placeholder="Category name..."]')).toBeNull()
    expect(w.emitted('close')).toBeUndefined()
  })
})
