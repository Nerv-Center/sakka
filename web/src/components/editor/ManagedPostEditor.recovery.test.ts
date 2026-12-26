/** ManagedPostEditor: browser copies restored from an earlier visit and version restores. */
import { expect, it, vi } from 'vitest'
import { flushPromises, type VueWrapper } from '@vue/test-utils'
import { markRaw } from 'vue'
import type { PostDocumentState, SaveFlight } from '../../editor/visual/save-flight'
import { documentFixture, ids, memoryStorage, postFixture } from '../../composables/visual-post/test-fixtures'
import { getPostDocument } from '../../api/post-documents'
import { HttpError } from '../../api/http-error'
import { api, clickSave, draftKey, editorStub, hoisted, mountEditor, named, notice, postKey, storedCopy, waitForAutomaticSave, server } from './ManagedPostEditor.test-support'
import { press } from './ManagedPostEditor.schedule-support'
// Loaded here, where the mocks below apply, before the helpers mount it.
import './ManagedPostEditor.vue'
vi.mock('../../composables/useAuth', async () => (await import('./ManagedPostEditor.test-support')).mocks.auth)
vi.mock('../../composables/useVisualPostDocument', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.visualDocument(await importOriginal()))
vi.mock('../../api/post-documents', async importOriginal => ({ ...await importOriginal<typeof import('../../api/post-documents')>(), ...(await import('./ManagedPostEditor.test-support')).api }))
vi.mock('../../composables/visual-post/preview', async () => (await import('./ManagedPostEditor.test-support')).mocks.preview)
vi.mock('../../composables/visual-post/refresh', async () => (await import('./ManagedPostEditor.test-support')).mocks.refresh)
vi.mock('../../api/client', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.client(await importOriginal()))

const inNotice = (wrapper: VueWrapper, name: string) => wrapper.findAll('.editor-notice button').find(button => button.text() === name)
const discard = (wrapper: VueWrapper) => inNotice(wrapper, 'Discard them')

it.each([['a restored copy', false], ['a restored copy with an unanswered save', true]])('restored changes wait for an edit before the first automatic save: %s', async (_, pending) => {
  const flights: SaveFlight[] = []
  hoisted.transport = async flight => { flights.push(flight); return postFixture(flight.requested.document, '2') }
  storedCopy('post', pending)
  // Timers are fake from the start, so a save the page schedules while it opens is counted too.
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'Date'] })
  const { owner } = await mountEditor(markRaw(postFixture()))
  expect(owner.recovered.value).toBe(true)
  await vi.advanceTimersByTimeAsync(60_000)
  await flushPromises()
  expect(flights).toHaveLength(0)
  owner.editMetadata({ summary: 'Touched' })
  await waitForAutomaticSave()
  expect(flights).toHaveLength(1)
})

it('shows restored changes with Discard them, which loads the last saved draft', async () => {
  hoisted.transport = vi.fn()
  const storage = storedCopy('post')
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  expect(wrapper.find('.editor-notice > span').text()).toBe('Unsaved changes from this browser were restored.')
  expect(wrapper.find('.editor-status').text()).not.toContain('Recovered')
  server.post = postFixture(documentFixture('Saved on the server'), '2')
  await discard(wrapper)!.trigger('click')
  await flushPromises()
  expect(getPostDocument).toHaveBeenCalledExactlyOnceWith(ids.post)
  expect(wrapper.emitted('restored')).toEqual([[postFixture(documentFixture('Saved on the server'), '2'), false]])
  expect(await storage.read(postKey)).toBeUndefined()
})

it('Discard them on a post that was never saved starts an empty draft', async () => {
  hoisted.transport = vi.fn()
  const storage = storedCopy('draft')
  const { wrapper, owner } = await mountEditor()
  expect(owner.snapshot.value.document.body).toBe('Unsent')
  await discard(wrapper)!.trigger('click')
  await flushPromises()
  expect(getPostDocument).not.toHaveBeenCalled()
  expect(wrapper.emitted('restored')).toEqual([[undefined, false]])
  expect(await storage.read(draftKey)).toBeUndefined()
})

it('a restored copy with an unanswered save offers Retry instead of Discard them', async () => {
  hoisted.transport = vi.fn()
  storedCopy('post', true)
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  expect(discard(wrapper)).toBeUndefined()
  expect(named(wrapper, 'Retry')).toBeDefined()
  expect(wrapper.find('.save-status').text()).toBe('Not saved: the server did not respond.')
})

const retry = async (wrapper: VueWrapper) => { await named(wrapper, 'Retry')!.trigger('click'); await flushPromises() }
const keep = async (wrapper: VueWrapper) => { await inNotice(wrapper, 'Keep my changes')!.trigger('click'); await flushPromises() }
/** Opens an article whose draft on the server is newer than the copy in this browser. */
async function openedOnNewerDraft(pending: boolean, transport: (flight: SaveFlight) => PostDocumentState, later?: string, revision = '2') {
  const flights: SaveFlight[] = []
  vi.stubGlobal('confirm', vi.fn(() => true))
  hoisted.transport = async flight => { flights.push(flight); return transport(flight) }
  const storage = storedCopy('post', pending, later)
  const mounted = await mountEditor(markRaw(postFixture(documentFixture('On the server'), revision)))
  expect(mounted.owner.conflict.value).toBe(true)
  return { flights, storage, ...mounted }
}
it.each([['Retry', retry], ['Ctrl+S', press]] as const)('%s sends a save without an answer again when the draft is newer, and learns that it was stored', async (_, act) => {
  const { flights, wrapper, owner } = await openedOnNewerDraft(true, flight => postFixture(flight.requested.document, '2'))
  await act(wrapper)
  expect(flights[0]?.requestId).toBe(ids.request)
  expect(flights.map(flight => flight.mode?.kind)).toEqual(['automatic', 'explicit'])
  expect(owner.conflict.value).toBe(false); expect(owner.dirty.value).toBe(false)
  expect(wrapper.find('.save-status').text()).toBe('Saved')
})

it('offers Keep my changes only once a save without an answer is settled', async () => {
  const { flights, wrapper, owner } = await openedOnNewerDraft(true, flight => {
    if (flight.expectedRevision === '1') throw new HttpError('Draft changed', 409, 'conflict')
    return postFixture(flight.requested.document, '3')
  })
  owner.editMetadata({ summary: 'Typed here' }); await owner.flushRecovery(); await flushPromises()
  expect(notice(wrapper)).toBe('Saved on this device')
  await retry(wrapper)
  expect(wrapper.find('.save-status').text()).toBe('Not saved')
  await keep(wrapper)
  expect(flights.map(flight => flight.expectedRevision)).toEqual(['1', '2'])
  expect(owner.conflict.value).toBe(false); expect(owner.dirty.value).toBe(false)
})

it('Keep my changes saves over a draft that somebody else saved after the save without an answer', async () => {
  let latest = postFixture(documentFixture('Theirs'), '3')
  const { flights, wrapper } = await openedOnNewerDraft(true, flight => {
    if (flight.requestId === ids.request) return postFixture(flight.requested.document, '2')
    if (flight.expectedRevision !== latest.draftRevision) throw new HttpError('Draft changed', 409, 'conflict')
    return latest = postFixture(flight.requested.document, '4')
  })
  vi.mocked(getPostDocument).mockResolvedValueOnce(latest)
  await retry(wrapper)
  expect(notice(wrapper)).toContain('A newer saved version exists. Review it before saving.')
  expect(wrapper.find('.save-status').text()).toBe('Not saved')
  await keep(wrapper)
  expect(flights.map(flight => flight.expectedRevision)).toEqual(['1', '2', '3'])
  expect(latest.document.body).toBe('Unsent')
  expect(wrapper.find('.save-status').text()).toBe('Saved')
})

it.each([
  ['View changes', async (wrapper: VueWrapper) => { wrapper.findComponent({ name: 'PostPageHeader' }).vm.$emit('viewChanges'); await flushPromises() }, 'automatic'],
  ['Ctrl+S', press, 'explicit'],
] as const)('%s learns that somebody else has replaced the text of a save without an answer', async (_, act, kind) => {
  const { flights, storage, wrapper, owner } = await openedOnNewerDraft(true, flight => postFixture(flight.requested.document, flight.expectedRevision === '1' ? '2' : '4'), undefined, '3')
  await act(wrapper)
  expect(flights).toHaveLength(1)
  expect(wrapper.find('.save-status').text()).toBe('Not saved')
  expect(notice(wrapper)).toContain('A newer saved version exists. Review it before saving.')
  expect(owner.saved.value?.document.body).toBe('On the server')
  expect(await storage.read(postKey)).toMatchObject({ baseRevision: '2', snapshot: { document: { body: 'Unsent' } } })
  vi.mocked(getPostDocument).mockResolvedValueOnce(postFixture(documentFixture('On the server'), '3'))
  await keep(wrapper)
  expect(flights.slice(1).map(flight => [flight.mode?.kind, flight.expectedRevision, flight.requested.document.body])).toEqual([[kind, '3', 'Unsent']])
  expect(wrapper.find('.save-status').text()).toBe('Saved')
})

it('says that text typed after a save without an answer is restored, once that save is stored', async () => {
  const { flights, wrapper, owner } = await openedOnNewerDraft(true, flight => postFixture(flight.requested.document, '2'), 'Later')
  wrapper.findComponent({ name: 'PostPageHeader' }).vm.$emit('viewChanges'); await flushPromises()
  expect(flights.map(flight => flight.requested.document.body)).toEqual(['Unsent'])
  expect(owner.dirty.value).toBe(true)
  expect(notice(wrapper)).toContain('Unsaved changes from this browser were restored.')
  expect(discard(wrapper)).toBeDefined()
})

it('Save draft on a restored copy says that the saved draft is newer', async () => {
  const { flights, wrapper } = await openedOnNewerDraft(false, flight => postFixture(flight.requested.document, '3'))
  expect(notice(wrapper)).toContain('Unsaved changes from this browser were restored.')
  await clickSave(wrapper)
  expect(flights).toEqual([])
  expect(notice(wrapper)).toContain('A newer saved version exists. Review it before saving.')
})

it('Keep my changes saves a restored copy that nobody has edited', async () => {
  const { flights, wrapper, owner } = await openedOnNewerDraft(false, flight => postFixture(flight.requested.document, '3'))
  await keep(wrapper)
  expect(flights.map(flight => flight.mode?.kind)).toEqual(['automatic'])
  expect(owner.dirty.value).toBe(false)
})

it('a discarded copy is not saved automatically when loading the saved draft fails', async () => {
  const flights: SaveFlight[] = []
  hoisted.transport = async flight => { flights.push(flight); return postFixture(flight.requested.document, '2') }
  const storage = storedCopy('post')
  vi.mocked(getPostDocument).mockRejectedValueOnce(new Error('Service unavailable'))
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'Date'] })
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  owner.editMetadata({ summary: 'Touched' })
  await discard(wrapper)!.trigger('click')
  await flushPromises()
  expect(wrapper.emitted('restored')).toBeUndefined()
  expect(notice(wrapper)).toBe('Service unavailable')
  await vi.advanceTimersByTimeAsync(60_000)
  await flushPromises()
  expect(flights).toHaveLength(0)
  expect(await storage.read(postKey)).toBeUndefined()
})

it('Discard them removes the copy when the text was already changed back to the saved draft', async () => {
  hoisted.transport = vi.fn()
  const storage = memoryStorage(), document = { ...postFixture().document, metadata: { ...postFixture().document.metadata, summary: 'Unsent' } }
  void storage.write(postKey, { version: 1, baseRevision: '1', snapshot: { revision: 3, document } })
  hoisted.storage = () => storage
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  expect(owner.recovered.value).toBe(true)
  owner.editMetadata({ summary: '' })
  expect(owner.dirty.value).toBe(false)
  await discard(wrapper)!.trigger('click')
  await flushPromises()
  expect(wrapper.emitted('restored')).toHaveLength(1)
  expect(await storage.read(postKey)).toBeUndefined()
})

it('a version restore that keeps local text during a composition keeps its browser copy and automatic save', async () => {
  const flights: SaveFlight[] = [], storage = memoryStorage()
  hoisted.transport = async flight => { flights.push(flight); return postFixture(flight.requested.document, '4') }
  hoisted.storage = () => storage
  vi.stubGlobal('confirm', vi.fn(() => true))
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'Date'] })
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  owner.editMetadata({ summary: 'Typed here' }); await owner.flushRecovery()
  await wrapper.findAll('.editor-status button').find(button => button.text() === 'Versions')!.trigger('click')
  editorStub.composing = true
  wrapper.findComponent({ name: 'ManagedVersionsDialog' }).vm.$emit('restore', { draftSlot: 2 })
  await flushPromises()
  editorStub.composing = false
  expect(notice(wrapper)).toBe('Version restored. Later local changes were kept; reopen the article to review them.')
  expect((await storage.read(postKey) as { snapshot: { document: { metadata: { summary: string } } } } | undefined)?.snapshot.document.metadata.summary).toBe('Typed here')
  await vi.advanceTimersByTimeAsync(60_000)
  await flushPromises()
  expect(flights.map(flight => flight.requested.document.metadata.summary)).toEqual(['Typed here'])
})

it('a version restore sends the selected source, and Versions gets the schedule', async () => {
  vi.stubGlobal('confirm', vi.fn(() => true))
  const schedule = { version: '3', savedRevision: '1', state: 'waiting' as const, dueAt: '2026-11-14T09:00:00Z', operationId: null }
  const { wrapper } = await mountEditor(markRaw({ ...postFixture(), schedule }))
  await wrapper.findAll('.editor-status button').find(button => button.text() === 'Versions')!.trigger('click')
  const versions = wrapper.findComponent({ name: 'ManagedVersionsDialog' })
  expect(versions.props('schedule')).toEqual(schedule)
  versions.vm.$emit('restore', { publishedVersion: 4 }); await flushPromises()
  expect(api.restorePostVersion).toHaveBeenLastCalledWith(ids.post, '1', { publishedVersion: 4 }, '3')
  expect(wrapper.emitted('restored')).toEqual([[postFixture(documentFixture('Restored version'), '3'), false]])
})

it('a refused restore closes Versions and shows the notice', async () => {
  vi.stubGlobal('confirm', vi.fn(() => true))
  api.restorePostVersion.mockRejectedValueOnce(new HttpError('Draft changed', 409, 'conflict'))
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  await wrapper.findAll('.editor-status button').find(button => button.text() === 'Versions')!.trigger('click')
  wrapper.findComponent({ name: 'ManagedVersionsDialog' }).vm.$emit('restore', { draftSlot: 2 }); await flushPromises()
  expect(wrapper.findComponent({ name: 'ManagedVersionsDialog' }).exists()).toBe(false)
  expect(notice(wrapper)).not.toBe('')
  expect(wrapper.emitted('restored')).toBeUndefined()
})
