import { afterEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

vi.mock('@/api/client', () => ({ createTheme: vi.fn() }))
import { createTheme } from '@/api/client'
import DuplicateThemeDialog from './DuplicateThemeDialog.vue'

enableAutoUnmount(afterEach)

// A disabled field loses the focus, and a failed request would not give it back.
it('keeps the focus in the name field through a failed request', async () => {
  let fail!: (e: Error) => void
  vi.mocked(createTheme).mockReturnValueOnce(new Promise((_, reject) => { fail = reject }))
  mount(DuplicateThemeDialog, {
    attachTo: document.body,
    props: { theme: 'harbour' },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] },
  })
  await flushPromises()
  const name = document.querySelector<HTMLInputElement>('dialog input')!
  expect(document.activeElement).toBe(name)
  document.querySelector('form')!.requestSubmit()
  await flushPromises()
  expect([name.readOnly, name.disabled]).toEqual([true, false])

  fail(new Error('disk full'))
  await flushPromises()
  expect(document.querySelector('dialog [role="alert"]')!.textContent).toContain('disk full')
  expect(document.activeElement === name).toBe(true)
  expect(name.readOnly).toBe(false)
})
