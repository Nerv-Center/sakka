import { afterEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

vi.mock('@/api/client', () => ({ deleteTheme: vi.fn() }))
import { deleteTheme } from '@/api/client'
import DeleteThemeDialog from './DeleteThemeDialog.vue'

enableAutoUnmount(afterEach)

async function pressDelete() {
  const wrapper = mount(DeleteThemeDialog, {
    props: { theme: 'harbour' },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { teleport: true } },
  })
  await wrapper.get('[data-testid="confirm-modal-confirm"]').trigger('click')
  await flushPromises()
  return wrapper
}
const disabled = (wrapper: Awaited<ReturnType<typeof pressDelete>>) =>
  ['confirm-modal-cancel', 'confirm-modal-confirm'].map(id => wrapper.get(`[data-testid="${id}"]`).attributes('disabled') !== undefined)

// The parent may still be navigating away; a second press would delete a theme that is gone.
it('stays busy after the theme is deleted', async () => {
  const wrapper = await pressDelete()
  expect(wrapper.emitted('deleted')).toHaveLength(1)
  expect(disabled(wrapper)).toEqual([true, true])
})

it('can be used again after a failure', async () => {
  vi.mocked(deleteTheme).mockRejectedValueOnce(new Error('disk full'))
  const wrapper = await pressDelete()
  expect(wrapper.emitted('deleted')).toBeUndefined()
  expect(disabled(wrapper)).toEqual([false, false])
})
