import { afterEach, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { createMemoryHistory, createRouter } from 'vue-router'

const auth = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return { ensureLoaded: vi.fn(async () => {}), checkFailedOnPage: ref(false), whoIsSignedIn: async () => ({ id: '2', name: 'Nora Lind', username: 'nora' }) }
})
vi.mock('@/composables/useAuth', () => ({ useAuth: () => auth }))
vi.mock('@/api/client', () => ({ listSpaces: vi.fn(async () => []) }))
vi.mock('@/api/post-lists', () => ({ listEveryReadablePost: vi.fn(async () => []) }))
// A tab left open during an update asks for a file that the server no longer has.
vi.mock('@/components/OtherUserDialog.vue', () => { throw new Error('404') })

import App from './App.vue'
import { nameAppUser, requestResponse } from '@/api/http-request'
import { useOtherUser } from '@/composables/useOtherUser'

afterEach(() => { nameAppUser(null); vi.unstubAllGlobals(); vi.restoreAllMocks() })

it('leaves the message in the page head when the window cannot be loaded', async () => {
  vi.spyOn(console, 'error').mockImplementation(() => {})
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/:path(.*)*', component: { template: '<div />' }, meta: { bareLayout: true } }] })
  await router.push('/write/one')
  const wrapper = mount(App, { global: { plugins: [router], stubs: { CommandPalette: true, HybridShell: true }, config: { errorHandler: () => {} } } })
  nameAppUser('1')
  vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({ code: 'user_changed' }), { status: 401 })))
  await requestResponse('/spaces').catch(() => {})
  await flushPromises()
  await vi.waitFor(() => expect(useOtherUser().windowClosed.value).toBe(true))
  wrapper.unmount()
})
