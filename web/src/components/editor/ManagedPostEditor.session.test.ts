/** ManagedPostEditor: what a session that ended, or another user signing in, lets the page send. */
import { expect, it, vi } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import { signedOut as endSession } from '../../api/http-request'
import { mountEditor, wrappers } from './ManagedPostEditor.test-support'
// Loaded here, where the mocks below apply, before the helpers mount it.
import './ManagedPostEditor.vue'
/** The meta of the route the app shows; `sessionEnds` sets it from the app's own route table. */
const routing = vi.hoisted(() => ({ meta: {} as Record<string, unknown> }))
vi.mock('../../router', () => ({ router: { push: vi.fn(async () => {}), currentRoute: { get value() { return { meta: routing.meta } } } } }))
vi.mock('../../composables/useAuth', async () => (await import('./ManagedPostEditor.test-support')).mocks.auth)
vi.mock('../../composables/useVisualPostDocument', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.visualDocument(await importOriginal()))
vi.mock('../../api/post-documents', async importOriginal => ({ ...await importOriginal<typeof import('../../api/post-documents')>(), ...(await import('./ManagedPostEditor.test-support')).api }))
vi.mock('../../composables/visual-post/preview', async () => (await import('./ManagedPostEditor.test-support')).mocks.preview)
vi.mock('../../composables/visual-post/refresh', async () => (await import('./ManagedPostEditor.test-support')).mocks.refresh)
vi.mock('../../api/client', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.client(await importOriginal()))

/** Ends the session as a 401 does on `path`, and returns where the app was sent. */
async function sessionEnds(path = '/write/blog/journal/a-story') {
  routing.meta = (await vi.importActual<typeof import('../../router')>('../../router')).router.resolve(path).meta
  const { router } = await import('../../router')
  vi.mocked(router.push).mockClear()
  endSession()
  await vi.dynamicImportSettled(); await flushPromises()
  return vi.mocked(router.push).mock.calls
}

it('keeps the page open after a 401 while it is shown, and sends to sign in once it is gone', async () => {
  const { wrapper } = await mountEditor()
  expect(await sessionEnds()).toEqual([])
  wrapper.unmount(); wrappers.splice(wrappers.indexOf(wrapper), 1)
  expect(await sessionEnds()).toEqual([['/login']])
})
