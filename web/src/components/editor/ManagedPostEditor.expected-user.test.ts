/** ManagedPostEditor: every request the page sends names the user it was opened for, so the server can refuse another user's session. */
import { expect, it, vi } from 'vitest'
import { flushPromises, type VueWrapper } from '@vue/test-utils'
import { markRaw } from 'vue'
import { requestResponse } from '../../api/http-request'
import type { EditorMediaOperations } from '../../editor/visual/editor-host'
import { mountEditor, waitForAutomaticSave, wrappers } from './ManagedPostEditor.test-support'
import { ids, postFixture } from '../../composables/visual-post/test-fixtures'
// Loaded here, where the mocks below apply, before the helpers mount it.
import './ManagedPostEditor.vue'

vi.mock('../../router', () => ({ router: { push: vi.fn(async () => {}) } }))
vi.mock('../../composables/useAuth', async () => (await import('./ManagedPostEditor.test-support')).mocks.auth)
vi.mock('../../api/client', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.client(await importOriginal()))
// The page's own save transport; only the browser copy of the text is kept in memory.
vi.mock('../../composables/useVisualPostDocument', async importOriginal => {
  const original = await importOriginal<typeof import('../../composables/useVisualPostDocument')>()
  const { createRecoveryStore } = await import('../../editor/visual/recovery')
  const { memoryStorage } = await import('../../composables/visual-post/test-fixtures')
  return { ...original, useVisualPostDocument: (options: Parameters<typeof original.useVisualPostDocument>[0]) =>
    original.useVisualPostDocument({ ...options, recovery: createRecoveryStore(memoryStorage()) }) }
})

/** Every request that left the page: method, address and the user it named. */
const sent: { request: string; user: string | null }[] = []
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } })
const post = `/api/post-documents/${ids.post}`
const operation = (status: string) => json({ id: 'operation', status, revision: 1, details: null })
let saved: unknown
function answer(method: string, url: string, body: unknown) {
  if (method === 'PUT' && url === post) return json(saved = postFixture(JSON.parse(String(body)).document, '2'))
  if (method === 'GET' && url === post) return json(saved)
  if (method === 'POST' && url === `${post}/publish`) return operation('queued')
  if (method === 'GET' && url === `${post}/publications/operation`) return operation('succeeded')
  if (method === 'GET' && url === '/api/spaces/blog/post-documents/preview-context') return json({ dependencyFingerprint: 'context' })
  if (method === 'GET' && url === '/api/spaces/blog/media') return json([])
  return json({ error: 'Not answered in this test' }, 500)
}
async function fetched(url: string, init: RequestInit = {}) {
  const method = init.method ?? 'GET'
  sent.push({ request: `${method} ${url}`, user: new Headers(init.headers).get('X-Sakka-Expected-User') })
  return answer(method, url, init.body)
}
/** The upload's XMLHttpRequest: records the request and answers with the stored file. */
class RecordingXhr {
  method = ''; url = ''; status = 0; responseText = ''; withCredentials = false
  headers: Record<string, string> = {}
  onload: (() => void) | null = null; onerror: (() => void) | null = null; ontimeout: (() => void) | null = null; onabort: (() => void) | null = null
  upload = { onprogress: null, onload: null }
  open(method: string, url: string) { this.method = method; this.url = url }
  setRequestHeader(name: string, value: string) { this.headers[name] = value }
  send() {
    sent.push({ request: `${this.method} ${this.url}`, user: this.headers['X-Sakka-Expected-User'] ?? null })
    this.status = 200; this.responseText = JSON.stringify([{ name: 'blog/photo.png', size: 1, url: '/media/blog/photo.png' }])
    queueMicrotask(() => this.onload?.())
  }
  abort() {}
}

const writing = (wrapper: VueWrapper) => wrapper.findComponent({ name: 'WritingEditor' })
const button = (wrapper: VueWrapper, text: string) => wrapper.findAll('button').find(found => found.text().startsWith(text))!

it('names the user it was opened for on every request it sends, and stops once it is gone', async () => {
  sent.length = 0
  vi.stubGlobal('fetch', vi.fn(fetched))
  vi.stubGlobal('XMLHttpRequest', RecordingXhr)
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  vi.useFakeTimers()
  owner.editMetadata({ summary: 'Typed in the background' })
  await waitForAutomaticSave()
  vi.useRealTimers()
  await (writing(wrapper).vm.$attrs.preview as { compile(): Promise<void> }).compile()
  const media = writing(wrapper).vm.$attrs.media as EditorMediaOperations
  await media.list('image')
  await media.upload({ file: new File(['x'], 'photo.png', { type: 'image/png' }), name: 'photo.png' })
  await wrapper.find('button[aria-label="Article settings"]').trigger('click'); await flushPromises()
  await button(wrapper, 'Publish now').trigger('click'); await flushPromises()
  // The page reads the post before it publishes. The publication is queued; its status check runs two seconds later, and once it succeeds the page reloads the post.
  vi.useFakeTimers()
  wrapper.findComponent({ name: 'PublishDialog' }).vm.$emit('publish', ''); await flushPromises()
  await vi.advanceTimersByTimeAsync(2_000); await flushPromises()
  vi.useRealTimers()
  expect(sent.map(({ request }) => request)).toEqual([
    `PUT ${post}`,
    'GET /api/spaces/blog/post-documents/preview-context',
    `POST ${post}/preview`,
    'GET /api/spaces/blog/media',
    'POST /api/media',
    `GET ${post}/versions?limit=50`,
    `GET ${post}`,
    `POST ${post}/publish`,
    `GET ${post}/publications/operation`,
    `GET ${post}`,
  ])
  expect(sent.filter(({ user }) => user !== '7')).toEqual([])

  wrapper.unmount(); wrappers.splice(wrappers.indexOf(wrapper), 1)
  await requestResponse('/spaces/blog/media')
  expect(sent.at(-1)).toEqual({ request: 'GET /api/spaces/blog/media', user: null })
})
