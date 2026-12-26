/** ManagedPostEditor: saving a post that another tab scheduled in the meantime. */
import { expect, it, vi } from 'vitest'
import { flushPromises, type VueWrapper } from '@vue/test-utils'
import { markRaw } from 'vue'
import type { PostDocumentState, PostSchedule, SaveFlight } from '../../editor/visual/save-flight'
import { HttpError } from '../../api/http-error'
import { deferred, documentFixture, postFixture } from '../../composables/visual-post/test-fixtures'
import { api, clickSave, editorStub, hoisted, mountEditor, notice, waitForAutomaticSave } from './ManagedPostEditor.test-support'
// Loaded here, where the mocks below apply, before the helpers mount it.
import './ManagedPostEditor.vue'
vi.mock('../../composables/useAuth', async () => (await import('./ManagedPostEditor.test-support')).mocks.auth)
vi.mock('../../composables/useVisualPostDocument', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.visualDocument(await importOriginal()))
vi.mock('../../api/post-documents', async importOriginal => ({ ...await importOriginal<typeof import('../../api/post-documents')>(), ...(await import('./ManagedPostEditor.test-support')).api }))
vi.mock('../../composables/visual-post/preview', async () => (await import('./ManagedPostEditor.test-support')).mocks.preview)
vi.mock('../../composables/visual-post/refresh', async () => (await import('./ManagedPostEditor.test-support')).mocks.refresh)
vi.mock('../../api/client', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.client(await importOriginal()))

const MISSED = 'This post has been scheduled in the meantime, without your last changes. Save again to include them.'
/** Whether the page says that the schedule publishes the post without its last changes. */
const missed = (wrapper: VueWrapper) => wrapper.findAll('.editor-notice').some(line => line.text() === MISSED)

/**
 * The server after another tab scheduled the draft it holds, revision 1 of the post this tab has open unless given. An explicit save moves
 * the schedule only when it names it, and text the server already holds gets no new revision.
 */
function scheduledElsewhere(held = postFixture()) {
  const flights: SaveFlight[] = []
  let saved = held
  const schedule: PostSchedule = { version: '1', savedRevision: held.draftRevision, state: 'waiting', dueAt: '2030-01-01T00:00:00Z', operationId: null }
  hoisted.transport = async flight => {
    flights.push(flight)
    const changed = JSON.stringify(flight.requested.document) !== JSON.stringify(saved.document)
    const draftRevision = changed ? String(Number(saved.draftRevision) + 1) : saved.draftRevision
    if (flight.mode?.kind === 'explicit' && flight.mode.expectedScheduleVersion === schedule.version) schedule.savedRevision = draftRevision
    saved = { ...postFixture(flight.requested.document, draftRevision), schedule: { ...schedule } }
    return saved
  }
  return { flights, schedule, latest: () => saved }
}
const known = (flights: SaveFlight[]) => flights.map(flight => flight.mode?.expectedScheduleVersion)

async function changeAddress(wrapper: VueWrapper) {
  await wrapper.find('button[aria-label="Article settings"]').trigger('click')
  wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('apply', { location: { category: 'journal', slug: 'night-market' }, metadata: {} })
  await flushPromises()
}

it('Save draft says when the post was scheduled in the meantime, and saving again includes the text', async () => {
  const { flights, schedule } = scheduledElsewhere()
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  owner.editMetadata({ summary: 'Unfinished' })
  await clickSave(wrapper)
  expect(known(flights)).toEqual([undefined])
  expect(schedule.savedRevision).toBe('1')
  expect(missed(wrapper)).toBe(true)
  await clickSave(wrapper)
  expect(known(flights)).toEqual([undefined, '1'])
  expect(schedule.savedRevision).toBe('2')
  expect(owner.saved.value?.schedule?.savedRevision).toBe(owner.saved.value?.draftRevision)
  expect(missed(wrapper)).toBe(false)
})

it('an address change that saves first says it, and saving again includes the text', async () => {
  const { flights, schedule, latest } = scheduledElsewhere()
  api.movePostDocument.mockImplementation(async (_postId, _revision, category, slug) => ({ ...latest(), location: { space: 'blog', category, slug } }))
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  owner.editMetadata({ summary: 'Unfinished' })
  await changeAddress(wrapper)
  expect(owner.saved.value?.location.slug).toBe('night-market')
  expect(missed(wrapper)).toBe(true)
  await clickSave(wrapper)
  expect(known(flights)).toEqual([undefined, '1'])
  expect(schedule.savedRevision).toBe('2')
  expect(missed(wrapper)).toBe(false)
})

it('an address change whose save includes the text takes the earlier notice away', async () => {
  const { schedule, latest } = scheduledElsewhere()
  api.movePostDocument.mockImplementation(async (_postId, _revision, category, slug) => ({ ...latest(), location: { space: 'blog', category, slug } }))
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  owner.editMetadata({ summary: 'Unfinished' })
  await clickSave(wrapper)
  expect(missed(wrapper)).toBe(true)
  owner.editMetadata({ summary: 'Finished' })
  await changeAddress(wrapper)
  expect(schedule.savedRevision).toBe('3')
  expect(missed(wrapper)).toBe(false)
})

it('says it at once after an automatic save, until a save includes the text', async () => {
  const { flights, schedule } = scheduledElsewhere()
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  vi.useFakeTimers()
  owner.editMetadata({ summary: 'Unfinished' })
  await waitForAutomaticSave()
  expect(missed(wrapper)).toBe(true)
  await clickSave(wrapper)
  expect(flights.map(flight => flight.mode?.kind)).toEqual(['automatic', 'explicit'])
  expect(known(flights)).toEqual([undefined, '1'])
  expect(schedule.savedRevision).toBe('2')
  expect(missed(wrapper)).toBe(false)
  owner.editMetadata({ summary: 'More' })
  await waitForAutomaticSave()
  expect(flights).toHaveLength(3)
  expect(missed(wrapper)).toBe(false)
})

it('says it when the answer to Save draft arrives only on the automatic retry', async () => {
  scheduledElsewhere()
  const answer = hoisted.transport
  let lost = true
  hoisted.transport = async flight => { if (lost) { lost = false; throw new TypeError('Failed to fetch') } return answer(flight) }
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  vi.useFakeTimers()
  owner.editMetadata({ summary: 'Unfinished' })
  await clickSave(wrapper)
  expect(owner.pendingSave.value?.mode?.kind).toBe('explicit')
  await waitForAutomaticSave()
  expect(owner.pendingSave.value).toBeFalsy()
  expect(missed(wrapper)).toBe(true)
})

it('cancelling the schedule takes the notice away', async () => {
  const { schedule } = scheduledElsewhere()
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  owner.editMetadata({ summary: 'Unfinished' })
  await clickSave(wrapper)
  expect(missed(wrapper)).toBe(true)
  vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({ ...schedule, version: '2', state: 'cancelled' }))))
  await wrapper.find('button[aria-label="Article settings"]').trigger('click')
  wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('cancel-schedule')
  await flushPromises()
  expect(missed(wrapper)).toBe(false)
  expect(notice(wrapper)).toBe('Schedule cancelled')
})

it.each([['without', '1', true], ['with', '2', false]] as const)('a restore whose answer has a schedule %s the restored text tells the page', async (_, savedRevision, unseen) => {
  vi.stubGlobal('confirm', vi.fn(() => true))
  const { schedule } = scheduledElsewhere()
  const restored = { ...postFixture(documentFixture('Restored version'), '2'), schedule: { ...schedule, savedRevision } }
  api.restorePostVersion.mockResolvedValueOnce(restored)
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  await wrapper.findAll('.editor-status button').find(button => button.text() === 'Versions')!.trigger('click')
  wrapper.findComponent({ name: 'ManagedVersionsDialog' }).vm.$emit('restore', { publishedVersion: 4 }); await flushPromises()
  expect(wrapper.emitted('restored')).toEqual([[restored, unseen]])
})

it('the editor opened after such a restore says it, and saving includes the text', async () => {
  const { flights, schedule } = scheduledElsewhere()
  const restored = { ...postFixture(documentFixture('Restored version'), '2'), schedule: { ...schedule } }
  const { wrapper } = await mountEditor(markRaw(restored), undefined, [], { scheduleUnseen: true })
  expect(missed(wrapper)).toBe(true)
  await clickSave(wrapper)
  expect(known(flights)).toEqual(['1'])
  expect(schedule.savedRevision).toBe('2')
  expect(missed(wrapper)).toBe(false)
})

it('opening a post with text saved after it was scheduled says nothing', async () => {
  const { schedule } = scheduledElsewhere()
  const { wrapper } = await mountEditor(markRaw({ ...postFixture(documentFixture('Saved automatically'), '2'), schedule: { ...schedule } }))
  expect(missed(wrapper)).toBe(false)
})

it('a schedule of the text on screen says nothing, but the next save does not move it unsaid', async () => {
  const { flights, schedule } = scheduledElsewhere()
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  owner.updateStatus({ ...postFixture(), schedule: { ...schedule } }); await flushPromises()
  expect(missed(wrapper)).toBe(false)
  owner.editMetadata({ summary: 'Unfinished' })
  await clickSave(wrapper)
  expect(known(flights)).toEqual([undefined])
  expect(missed(wrapper)).toBe(true)
  await clickSave(wrapper)
  expect(known(flights)).toEqual([undefined, '1'])
  expect(missed(wrapper)).toBe(false)
})

it('keeping my text after a conflict does not move the schedule the conflict brought', async () => {
  vi.stubGlobal('confirm', vi.fn(() => true))
  const { flights, schedule, latest } = scheduledElsewhere(postFixture(documentFixture('Theirs'), '2'))
  const save = hoisted.transport
  hoisted.transport = async () => { hoisted.transport = save; throw new HttpError('Draft changed', 409, 'conflict') }
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  owner.editMetadata({ summary: 'Mine' })
  await clickSave(wrapper)
  expect(owner.conflict.value).toBe(true)
  api.getPostDocument.mockResolvedValueOnce({ ...latest(), schedule: { ...schedule } })
  wrapper.findComponent({ name: 'ManagedEditorNotice' }).vm.$emit('keep'); await flushPromises()
  await clickSave(wrapper)
  expect(known(flights)).toEqual([undefined])
  expect(schedule.savedRevision).toBe('2')
  expect(missed(wrapper)).toBe(true)
})

it('a restore that keeps the local text shows its own message and the notice', async () => {
  vi.stubGlobal('confirm', vi.fn(() => true))
  const { schedule } = scheduledElsewhere()
  api.restorePostVersion.mockResolvedValueOnce({ ...postFixture(documentFixture('Restored version'), '2'), schedule: { ...schedule } } as PostDocumentState)
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  await wrapper.findAll('.editor-status button').find(button => button.text() === 'Versions')!.trigger('click')
  editorStub.composing = true
  wrapper.findComponent({ name: 'ManagedVersionsDialog' }).vm.$emit('restore', { publishedVersion: 4 }); await flushPromises()
  expect(wrapper.emitted('restored')).toBeUndefined()
  expect(notice(wrapper)).toBe('Version restored. Later local changes were kept; reopen the article to review them.')
  expect(missed(wrapper)).toBe(true)
})

/** The page after an automatic save brought a schedule of older text. */
async function missedOnScreen() {
  const server = scheduledElsewhere()
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  vi.useFakeTimers()
  owner.editMetadata({ summary: 'Unfinished' })
  await waitForAutomaticSave()
  expect(missed(wrapper)).toBe(true)
  return { ...server, wrapper, owner }
}

it('the notice goes when another tab cancelled the schedule', async () => {
  const { wrapper, owner, schedule } = await missedOnScreen()
  schedule.state = 'cancelled'
  owner.editMetadata({ summary: 'More' })
  await waitForAutomaticSave()
  expect(missed(wrapper)).toBe(false)
})

it('the notice stays when cancelling the schedule fails', async () => {
  const { wrapper } = await missedOnScreen()
  vi.stubGlobal('fetch', vi.fn(async () => { throw new TypeError('Failed to fetch') }))
  await wrapper.find('button[aria-label="Article settings"]').trigger('click')
  wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('cancel-schedule'); await flushPromises()
  expect(notice(wrapper)).toContain('Failed to fetch')
  expect(missed(wrapper)).toBe(true)
})

it('the notice does not cover that the deletion is queued', async () => {
  vi.stubGlobal('confirm', vi.fn(() => true))
  const { wrapper } = await missedOnScreen()
  api.deletePostDocument.mockResolvedValueOnce({ id: 'operation', status: 'queued', revision: 2, details: null })
  await wrapper.find('button[aria-label="Article settings"]').trigger('click')
  wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('delete'); await flushPromises()
  expect(notice(wrapper)).toBe('Deletion queued')
  expect(missed(wrapper)).toBe(true)
})

/** Ctrl+S pressed twice while an automatic save waits for its answer, which `answer` gives. */
async function savePressedWhileSaving() {
  const { flights } = scheduledElsewhere(), save = hoisted.transport, held = deferred<void>()
  hoisted.transport = async flight => { hoisted.transport = save; const state = await save(flight); await held.promise; return state }
  const mounted = await mountEditor(markRaw(postFixture()))
  vi.useFakeTimers()
  mounted.owner.editMetadata({ summary: 'Unfinished' })
  await waitForAutomaticSave()
  for (let press = 0; press < 2; press++) { await mounted.wrapper.get('main').trigger('keydown', { key: 's', ctrlKey: true }); await flushPromises() }
  expect(flights).toHaveLength(1)
  return { ...mounted, flights, answer: async () => { held.resolve(); await flushPromises() } }
}

it('Ctrl+S during an automatic save saves once after it', async () => {
  const { flights, answer } = await savePressedWhileSaving()
  await answer()
  expect(flights.map(flight => flight.mode?.kind)).toEqual(['automatic', 'explicit'])
})

it.each(['unmount', 'canLeave', 'canSignOut', 'stopForSignOut'] as const)('Ctrl+S during an automatic save sends nothing after %s', async step => {
  vi.stubGlobal('confirm', vi.fn(() => true))
  const { wrapper, flights, answer } = await savePressedWhileSaving()
  if (step === 'unmount') wrapper.unmount()
  else void (wrapper.vm as unknown as Record<typeof step, () => unknown>)[step]()
  await answer()
  expect(flights).toHaveLength(1)
})
