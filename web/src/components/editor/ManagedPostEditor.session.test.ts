/** ManagedPostEditor: what a session that ended, or another user signing in, lets the page send. */
import { expect, it, vi } from 'vitest'
import { flushPromises, type VueWrapper } from '@vue/test-utils'
import { markRaw } from 'vue'
import { signedOut as endSession } from '../../api/http-request'
import { SignedOutError } from '../../api/http-error'
import type { EditorMediaOperations } from '../../editor/visual/editor-host'
import { answers, api, auth, mountEditor, notice, signInAs, waitForAutomaticSave, wrappers } from './ManagedPostEditor.test-support'
import { documentFixture, ids, postFixture } from '../../composables/visual-post/test-fixtures'
// Loaded here, where the mocks below apply, before the helpers mount it.
import './ManagedPostEditor.vue'
/** The meta of the route the app shows; `sessionEnds` sets it from the app's own route table. */
const routing = vi.hoisted(() => ({ meta: {} as Record<string, unknown> }))
/** The media and table source requests the page's operations send. */
const sent = vi.hoisted(() => ({
  list: vi.fn(async (_space: string) => [] as unknown[]),
  upload: vi.fn(async (request: { name: string }) => ({ name: `blog/${request.name}`, url: `/media/blog/${request.name}`, size: 1 })),
  snapshot: vi.fn(async () => { throw new Error('No snapshot in this test') }),
  context: vi.fn(async () => ({ dependencyFingerprint: 'context' })),
  preview: vi.fn(async () => { throw new Error('No preview in this test') }),
  publication: vi.fn(async () => ({ id: 'operation', status: 'succeeded', revision: 2, details: null })),
}))
vi.mock('../../router', () => ({ router: { push: vi.fn(async () => {}), currentRoute: { get value() { return { meta: routing.meta } } } } }))
vi.mock('../../composables/useAuth', async () => (await import('./ManagedPostEditor.test-support')).mocks.auth)
vi.mock('../../composables/useVisualPostDocument', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.visualDocument(await importOriginal()))
vi.mock('../../api/post-documents', async importOriginal => ({ ...await importOriginal<typeof import('../../api/post-documents')>(), ...(await import('./ManagedPostEditor.test-support')).api,
  getDocumentPreviewContext: sent.context, previewPostDocument: sent.preview, getPostPublication: sent.publication }))
vi.mock('../../api/client', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.client(await importOriginal()))
vi.mock('../../api/media', async importOriginal => ({ ...await importOriginal<typeof import('../../api/media')>(), listSpaceMedia: sent.list }))
vi.mock('../../api/media-upload', async importOriginal => ({ ...await importOriginal<typeof import('../../api/media-upload')>(), uploadMediaFile: sent.upload }))
vi.mock('../../api/table-sources', async importOriginal => ({ ...await importOriginal<typeof import('../../api/table-sources')>(), fetchTableSnapshot: sent.snapshot }))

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

/** A saved post with one linked table, so a table refresh reaches its request. */
async function postWithTable() {
  const hash = async (value: string) => Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(value))), byte => byte.toString(16).padStart(2, '0')).join('')
  const document = documentFixture()
  document.tableSources = [{ version: 1, id: ids.binding, connectionId: ids.connection, connectionRevision: '1', resolution: 'linked',
    snapshot: { id: ids.snapshot, csvUtf8: 'A\n', sha256: await hash('A\n'), fetchedAt: '2020-10-27T10:00:00Z' } }]
  return markRaw(postFixture(document))
}
const status = (wrapper: VueWrapper) => wrapper.find('.save-status').text()
const signedOutStatus = 'You are signed out. Sign in again to save.'
const writing = (wrapper: VueWrapper) => wrapper.findComponent({ name: 'WritingEditor' })
const mediaOf = (wrapper: VueWrapper) => writing(wrapper).vm.$attrs.media as EditorMediaOperations
/** Uploads, lists and refreshes once, and says which of them sent a request. */
async function useEverything(wrapper: VueWrapper) {
  sent.list.mockClear(); sent.upload.mockClear(); sent.snapshot.mockClear()
  const media = mediaOf(wrapper)
  const upload = await media.upload({ file: new File(['x'], 'photo.png', { type: 'image/png' }), name: 'photo.png' }).then(() => 'uploaded', (reason: Error) => reason.message)
  const list = await media.list('image').then(() => 'listed', (reason: Error) => reason.name)
  writing(wrapper).vm.$emit('requestTableRefresh', ids.binding); await flushPromises()
  return { upload, list, sent: { upload: sent.upload.mock.calls.length, list: sent.list.mock.calls.length, refresh: sent.snapshot.mock.calls.length } }
}

it('sends no upload, media list or table refresh while signed out, and sends them again once the author is back', async () => {
  const flights = answers('signed_out')
  const { wrapper, owner } = await mountEditor(await postWithTable())
  vi.useFakeTimers()
  owner.editMetadata({ summary: 'Typed before the session ended' })
  await waitForAutomaticSave()
  expect(flights).toHaveLength(1)
  expect(status(wrapper)).toBe(signedOutStatus)
  vi.useRealTimers()
  expect(await useEverything(wrapper)).toEqual({ upload: 'signed_out', list: 'SignedOutError', sent: { upload: 0, list: 0, refresh: 0 } })
  signInAs('7'); await flushPromises()
  expect(status(wrapper)).not.toBe(signedOutStatus)
  expect(await useEverything(wrapper)).toEqual({ upload: 'uploaded', list: 'listed', sent: { upload: 1, list: 1, refresh: 1 } })
})

it('signs the page out when loading the version counts finds the session ended', async () => {
  answers()
  api.getPostVersions.mockRejectedValue(new SignedOutError())
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  await wrapper.find('button[aria-label="Article settings"]').trigger('click'); await flushPromises()
  expect(api.getPostVersions).toHaveBeenCalledTimes(1)
  expect(status(wrapper)).toBe(signedOutStatus)
})

it('signs the page out when another user is signed in, sends nothing for it, and resumes when the author is back', async () => {
  const flights = answers()
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  vi.useFakeTimers()
  // A lookup that fails says nothing about who is signed in.
  signInAs(null); await flushPromises()
  expect(status(wrapper)).toBe('Saved')
  signInAs('8'); await flushPromises()
  expect(status(wrapper)).toBe(signedOutStatus)
  owner.editMetadata({ summary: 'Typed while someone else is signed in' })
  await waitForAutomaticSave()
  expect(flights).toHaveLength(0)
  expect(status(wrapper)).toBe(signedOutStatus)
  signInAs('7'); await flushPromises()
  await waitForAutomaticSave()
  expect(flights).toHaveLength(1)
  expect(flights[0]!.requested.document.metadata.summary).toBe('Typed while someone else is signed in')
  expect(status(wrapper)).toBe('Saved')
})

it('takes only the newest answer to who is signed in', async () => {
  const flights = answers()
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  vi.useFakeTimers()
  let answerFirst!: (id: string) => void
  const lookups = [new Promise<string>(resolve => { answerFirst = resolve }), Promise.resolve('8')]
  auth.currentUserId = vi.fn(() => lookups.shift()!)
  window.dispatchEvent(new Event('focus')); window.dispatchEvent(new Event('focus'))
  await flushPromises()
  expect(status(wrapper)).toBe(signedOutStatus)
  // The older lookup answers last, with the author: someone else is still signed in.
  answerFirst('7'); await flushPromises()
  expect(status(wrapper)).toBe(signedOutStatus)
  owner.editMetadata({ summary: 'Typed while someone else is signed in' })
  await waitForAutomaticSave()
  expect(flights).toHaveLength(0)
})

it('sends no publish and no preview while another user is signed in, and sends them once the author is back', async () => {
  answers()
  api.publishPostDocument.mockResolvedValue({ id: 'operation', status: 'succeeded', revision: 2, details: null })
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  const preview = writing(wrapper).vm.$attrs.preview as { compile(): Promise<void> }
  const openPublish = async () => { await wrapper.findAll('button').find(button => button.text().startsWith('Publish now'))!.trigger('click'); await flushPromises() }
  const confirmPublish = async () => { wrapper.findComponent({ name: 'PublishDialog' }).vm.$emit('publish', ''); await flushPromises() }
  // The publish dialog is open when someone else signs in.
  await openPublish()
  signInAs('8'); await flushPromises()
  expect(status(wrapper)).toBe(signedOutStatus)
  await confirmPublish()
  await preview.compile()
  expect(api.publishPostDocument).not.toHaveBeenCalled()
  expect(sent.context).not.toHaveBeenCalled()
  expect(sent.preview).not.toHaveBeenCalled()
  signInAs('7'); await flushPromises()
  // The refused publish stays waiting; Retry in the notice sends it.
  wrapper.findComponent({ name: 'ManagedEditorNotice' }).vm.$emit('retry'); await flushPromises()
  await preview.compile()
  expect(api.publishPostDocument).toHaveBeenCalledTimes(1)
  expect(sent.context).toHaveBeenCalledTimes(1)
  expect(sent.preview).toHaveBeenCalledTimes(1)
})

it('waits without a notice while signed out during a publication, then checks its status once the author is back', async () => {
  answers()
  api.publishPostDocument.mockResolvedValue({ id: 'operation', status: 'queued', revision: 2, details: null })
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  vi.useFakeTimers()
  await wrapper.findAll('button').find(button => button.text().startsWith('Publish now'))!.trigger('click'); await flushPromises()
  wrapper.findComponent({ name: 'PublishDialog' }).vm.$emit('publish', ''); await flushPromises()
  expect(notice(wrapper)).toBe('Publication queued')
  sent.publication.mockClear()
  signInAs('8'); await flushPromises()
  await vi.advanceTimersByTimeAsync(6_000); await flushPromises()
  expect(sent.publication).not.toHaveBeenCalled()
  expect(notice(wrapper)).not.toContain('Checking again')
  signInAs('7'); await flushPromises()
  await vi.advanceTimersByTimeAsync(2_000); await flushPromises()
  expect(sent.publication).toHaveBeenCalledTimes(1)
  expect(notice(wrapper)).toBe('Article published')
})
