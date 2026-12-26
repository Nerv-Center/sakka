/** ManagedPostEditor: saving a post that another tab scheduled in the meantime. */
import { expect, it, vi } from 'vitest'
import { flushPromises, type VueWrapper } from '@vue/test-utils'
import { markRaw } from 'vue'
import type { PostDocumentState, PostSchedule, SaveFlight } from '../../editor/visual/save-flight'
import { HttpError, SignedOutError } from '../../api/http-error'
import { discardPostDraft } from '../../api/post-documents'
import { deferred, documentFixture, postFixture } from '../../composables/visual-post/test-fixtures'
import { api, clickSave, editorStub, hoisted, mountEditor, notice, server, signInAs, waitForAutomaticSave } from './ManagedPostEditor.test-support'
// Loaded here, where the mocks below apply, before the helpers mount it.
import './ManagedPostEditor.vue'
vi.mock('../../composables/useAuth', async () => (await import('./ManagedPostEditor.test-support')).mocks.auth)
vi.mock('../../composables/useVisualPostDocument', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.visualDocument(await importOriginal()))
vi.mock('../../api/post-documents', async importOriginal => ({ ...await importOriginal<typeof import('../../api/post-documents')>(), ...(await import('./ManagedPostEditor.test-support')).api }))
vi.mock('../../composables/visual-post/preview', async () => (await import('./ManagedPostEditor.test-support')).mocks.preview)
vi.mock('../../composables/visual-post/refresh', async () => (await import('./ManagedPostEditor.test-support')).mocks.refresh)
vi.mock('../../api/client', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.client(await importOriginal()))

const MISSED = 'This post is scheduled without the latest changes. Save again to include them.'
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

it.each([['without', '1'], ['with', '2']] as const)('a restore whose answer has a schedule %s the restored text tells the page that the author has not seen it', async (_, savedRevision) => {
  vi.stubGlobal('confirm', vi.fn(() => true))
  const { schedule } = scheduledElsewhere()
  const restored = { ...postFixture(documentFixture('Restored version'), '2'), schedule: { ...schedule, savedRevision } }
  api.restorePostVersion.mockResolvedValueOnce(restored)
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  await wrapper.findAll('.editor-status button').find(button => button.text() === 'Versions')!.trigger('click')
  wrapper.findComponent({ name: 'ManagedVersionsDialog' }).vm.$emit('restore', { publishedVersion: 4 }); await flushPromises()
  expect(wrapper.emitted('restored')).toEqual([[restored, true]])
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
  const elsewhere = scheduledElsewhere()
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  vi.useFakeTimers()
  owner.editMetadata({ summary: 'Unfinished' })
  await waitForAutomaticSave()
  expect(missed(wrapper)).toBe(true)
  return { ...elsewhere, wrapper, owner }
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

/** Presses Ctrl+S, which reaches the page from the element the author types in. */
async function press(wrapper: VueWrapper, options: KeyboardEventInit = {}) {
  await wrapper.get('main').trigger('keydown', { key: 's', ctrlKey: true, ...options }); await flushPromises()
}
/** Holds back the answer to the next save until `answer`, which loses it when given `lost`. */
function heldAnswer() {
  const save = hoisted.transport, held = deferred<void>()
  hoisted.transport = async flight => { hoisted.transport = save; const state = await save(flight); await held.promise; return state }
  return async (lost?: 'lost') => {
    if (lost) held.reject(new TypeError('Failed to fetch')); else held.resolve()
    await flushPromises()
  }
}
/** An unfinished change whose automatic save waits for its answer, on a post that another tab scheduled or whose schedule is on screen. */
async function savingAutomatically(onScreen = false) {
  const elsewhere = scheduledElsewhere(), answer = heldAnswer()
  const mounted = await mountEditor(markRaw({ ...postFixture(), schedule: onScreen ? { ...elsewhere.schedule } : null }))
  vi.useFakeTimers()
  mounted.owner.editMetadata({ summary: 'Unfinished' })
  await waitForAutomaticSave()
  expect(elsewhere.flights).toHaveLength(1)
  return { ...elsewhere, ...mounted, answer }
}
const kinds = (flights: SaveFlight[]) => flights.map(flight => flight.mode?.kind)

it('Ctrl+S pressed twice during an automatic save saves once after it, and does not move the schedule its answer brings', async () => {
  const { wrapper, flights, schedule, answer } = await savingAutomatically()
  await press(wrapper); await press(wrapper)
  expect(flights).toHaveLength(1)
  await answer()
  expect(kinds(flights)).toEqual(['automatic', 'explicit'])
  expect(known(flights)).toEqual([undefined, undefined])
  expect(schedule.savedRevision).toBe('1')
  expect(missed(wrapper)).toBe(true)
  await press(wrapper)
  expect(schedule.savedRevision).toBe('2')
  expect(missed(wrapper)).toBe(false)
})

it('Ctrl+S pressed twice saves once', async () => {
  const { flights, schedule } = scheduledElsewhere(), answer = heldAnswer()
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  owner.editMetadata({ summary: 'Unfinished' })
  await press(wrapper); await press(wrapper)
  await answer()
  expect(kinds(flights)).toEqual(['explicit'])
  expect(schedule.savedRevision).toBe('1')
  expect(missed(wrapper)).toBe(true)
})

it('Ctrl+S again after more typing saves that text too, and does not move the schedule the first answer brings', async () => {
  const { flights, schedule } = scheduledElsewhere(), answer = heldAnswer()
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  owner.editMetadata({ summary: 'Unfinished' })
  await press(wrapper)
  owner.editMetadata({ summary: 'More' })
  await press(wrapper)
  await answer()
  expect(kinds(flights)).toEqual(['explicit', 'explicit'])
  expect(known(flights)).toEqual([undefined, undefined])
  expect(owner.dirty.value).toBe(false)
  expect(schedule.savedRevision).toBe('1')
  expect(missed(wrapper)).toBe(true)
})

it('Ctrl+S while the save it waited for goes out saves the text typed since', async () => {
  const { wrapper, owner, flights, schedule, answer } = await savingAutomatically(true)
  await press(wrapper)
  const answerExplicit = heldAnswer()
  await answer()
  expect(kinds(flights)).toEqual(['automatic', 'explicit'])
  owner.editMetadata({ summary: 'More' })
  await press(wrapper)
  await answerExplicit()
  expect(kinds(flights)).toEqual(['automatic', 'explicit', 'explicit'])
  expect(known(flights)).toEqual(['1', '1', '1'])
  expect(schedule.savedRevision).toBe('3')
  expect(missed(wrapper)).toBe(false)
})

it('text typed after Ctrl+S, before its save goes out, is saved but not scheduled', async () => {
  const { wrapper, owner, flights, schedule, answer } = await savingAutomatically(true)
  await press(wrapper)
  owner.editMetadata({ summary: 'Half a sen' })
  await answer()
  expect(kinds(flights)).toEqual(['automatic', 'explicit'])
  expect(flights[1]!.requested.document.metadata.summary).toBe('Half a sen')
  expect(schedule.savedRevision).toBe('1')
  expect(missed(wrapper)).toBe(true)
  await press(wrapper)
  expect(schedule.savedRevision).toBe('3')
  expect(missed(wrapper)).toBe(false)
})

it('a held Ctrl+S in the source editor saves once', async () => {
  const { flights } = scheduledElsewhere()
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  owner.editMetadata({ summary: 'Unfinished' })
  const writing = wrapper.findComponent({ name: 'WritingEditor' })
  // CodeMirror runs its own Ctrl+S for each repeat, prevents the browser's and lets the event go on.
  writing.element.addEventListener('keydown', (event: Event) => { event.preventDefault(); writing.vm.$emit('save') })
  for (const repeat of [false, true, true]) {
    writing.element.dispatchEvent(new KeyboardEvent('keydown', { key: 's', ctrlKey: true, bubbles: true, cancelable: true, repeat }))
    await flushPromises()
  }
  expect(kinds(flights)).toEqual(['explicit'])
})

it.each(['unmount', 'stopForSignOut'] as const)('Ctrl+S during an automatic save sends nothing after %s', async step => {
  const { wrapper, flights, answer } = await savingAutomatically()
  await press(wrapper)
  if (step === 'unmount') wrapper.unmount()
  else (wrapper.vm as unknown as Record<typeof step, () => void>)[step]()
  await answer()
  expect(flights).toHaveLength(1)
})

it.each(['canLeave', 'canSignOut'] as const)('%s waits for the save that Ctrl+S asked for during an automatic save', async step => {
  const { wrapper, flights, schedule, answer } = await savingAutomatically(true)
  await press(wrapper)
  const allowed = vi.fn()
  void (wrapper.vm as unknown as Record<typeof step, () => Promise<boolean>>)[step]().then(allowed)
  await flushPromises()
  expect(allowed).not.toHaveBeenCalled()
  await answer()
  expect(allowed).toHaveBeenCalledExactlyOnceWith(true)
  expect(kinds(flights)).toEqual(['automatic', 'explicit'])
  expect(schedule.savedRevision).toBe('2')
})

it('leaving waits a few seconds for that save, then goes on with the copy in this browser', async () => {
  const { wrapper } = await savingAutomatically(true)
  await press(wrapper)
  const allowed = vi.fn()
  void (wrapper.vm as unknown as { canLeave(): Promise<boolean> }).canLeave().then(allowed)
  await flushPromises()
  expect(allowed).not.toHaveBeenCalled()
  await vi.advanceTimersByTimeAsync(3_000); await flushPromises()
  expect(allowed).toHaveBeenCalledExactlyOnceWith(true)
})

it('leaving asks nothing when the logout goes ahead while it waits for a save', async () => {
  const confirm = vi.fn(() => true)
  vi.stubGlobal('confirm', confirm)
  const { wrapper, answer } = await savingAutomatically(true)
  await press(wrapper)
  const page = wrapper.vm as unknown as { canLeave(): Promise<boolean>; stopForSignOut(): void }, allowed = page.canLeave()
  await flushPromises()
  page.stopForSignOut()
  await answer('lost')
  expect(await allowed).toBe(true)
  expect(confirm).not.toHaveBeenCalled()
})

it.each(['by itself', 'with Ctrl+S'] as const)('an automatic save without an answer is sent again %s, then the save the author asked for', async way => {
  const { wrapper, owner, flights, schedule, answer } = await savingAutomatically(true)
  if (way === 'by itself') await press(wrapper)
  await answer('lost')
  expect(owner.pendingSave.value?.mode?.kind).toBe('automatic')
  if (way === 'by itself') { await vi.advanceTimersByTimeAsync(10_000); await flushPromises() }
  else await press(wrapper)
  expect(kinds(flights)).toEqual(['automatic', 'automatic', 'explicit'])
  expect(known(flights).at(-1)).toBe('1')
  expect(schedule.savedRevision).toBe('2')
  expect(owner.pendingSave.value).toBeFalsy()
})

it('the save after such a retry is sent again by itself when it gets no answer either', async () => {
  const { wrapper, owner, flights, schedule, answer } = await savingAutomatically(true)
  await press(wrapper)
  await answer('lost')
  const save = hoisted.transport
  hoisted.transport = async flight => {
    if (flight.mode?.kind !== 'explicit') return save(flight)
    hoisted.transport = save
    throw new TypeError('Failed to fetch')
  }
  await vi.advanceTimersByTimeAsync(10_000); await flushPromises()
  expect(owner.pendingSave.value?.mode?.kind).toBe('explicit')
  await vi.advanceTimersByTimeAsync(60_000); await flushPromises()
  expect(owner.pendingSave.value).toBeFalsy()
  expect(kinds(flights)).toEqual(['automatic', 'automatic', 'explicit'])
  expect(schedule.savedRevision).toBe('2')
})

it('Ctrl+S before the session ended is sent once the author has signed in again', async () => {
  const { flights, schedule } = scheduledElsewhere(), save = hoisted.transport, held = deferred<void>()
  hoisted.transport = async () => { hoisted.transport = save; await held.promise; throw new SignedOutError() }
  const { wrapper, owner } = await mountEditor(markRaw({ ...postFixture(), schedule: { ...schedule } }))
  vi.useFakeTimers()
  owner.editMetadata({ summary: 'Unfinished' })
  await waitForAutomaticSave()
  await press(wrapper)
  held.resolve(); await flushPromises()
  expect(wrapper.get('.signed-out-state').text()).toBe('Signed out')
  signInAs('7')
  window.dispatchEvent(new Event('focus')); await flushPromises()
  await waitForAutomaticSave()
  expect(kinds(flights)).toEqual(['explicit'])
  expect(owner.dirty.value).toBe(false)
  expect(schedule.savedRevision).toBe('2')
})

it('Ctrl+S during the save that Schedule makes first saves the text typed since, and says that it is not scheduled', async () => {
  const { flights, schedule, latest } = scheduledElsewhere(), held = deferred<void>()
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  const save = hoisted.transport
  schedule.state = 'cancelled'
  hoisted.transport = async flight => { hoisted.transport = save; const state = await save(flight); await held.promise; return state }
  vi.stubGlobal('fetch', vi.fn(async () => {
    Object.assign(schedule, { version: '2', state: 'waiting', savedRevision: latest().draftRevision })
    server.post = { ...latest(), schedule: { ...schedule } }
    return new Response(JSON.stringify(schedule))
  }))
  owner.editMetadata({ summary: 'Scheduled' })
  await wrapper.find('button[aria-label="Article settings"]').trigger('click')
  wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('schedule'); await flushPromises()
  await wrapper.get('input[type="datetime-local"]').setValue('2099-01-01T10:00')
  await wrapper.findAll('.modal-actions button').find(item => item.text() === 'Schedule')!.trigger('click'); await flushPromises()
  owner.editMetadata({ summary: 'Typed since' })
  await press(wrapper)
  expect(flights).toHaveLength(1)
  held.resolve(); await flushPromises(); await flushPromises()
  expect(kinds(flights)).toEqual(['explicit', 'explicit'])
  expect(flights[1]!.requested.document.metadata.summary).toBe('Typed since')
  expect(schedule.savedRevision).toBe('2')
  expect(missed(wrapper)).toBe(true)
})

it('text typed after Ctrl+S is not scheduled when an automatic save without an answer is sent again later', async () => {
  const { wrapper, owner, flights, schedule, answer } = await savingAutomatically(true)
  await press(wrapper)
  await answer('lost')
  owner.editMetadata({ summary: 'Half a sen' })
  await vi.advanceTimersByTimeAsync(10_000); await flushPromises()
  expect(kinds(flights)).toEqual(['automatic', 'automatic', 'explicit'])
  expect(flights[2]!.requested.document.metadata.summary).toBe('Half a sen')
  expect(schedule.savedRevision).toBe('1')
  expect(missed(wrapper)).toBe(true)
})

it('Ctrl+S is forgotten when the request it waited for is refused', async () => {
  const { wrapper, owner, flights, answer } = await savingAutomatically(true)
  await press(wrapper)
  await answer('lost')
  const save = hoisted.transport
  hoisted.transport = async () => { hoisted.transport = save; throw new HttpError('Too large', 413, 'too_large') }
  await vi.advanceTimersByTimeAsync(10_000); await flushPromises()
  expect(owner.pendingSave.value).toBeFalsy()
  const later = heldAnswer()
  owner.editMetadata({ summary: 'Later' })
  await waitForAutomaticSave()
  await later('lost')
  await vi.advanceTimersByTimeAsync(30_000); await flushPromises()
  expect(kinds(flights)).toEqual(['automatic', 'automatic', 'automatic'])
})

it('Discard changes brings a schedule from another tab as one the author has not seen', async () => {
  const { schedule } = scheduledElsewhere()
  const live = { ...postFixture(documentFixture('Live'), '3'), schedule: { ...schedule, savedRevision: '3' } }
  vi.mocked(discardPostDraft).mockResolvedValueOnce(live)
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  wrapper.findComponent({ name: 'PostPageHeader' }).vm.$emit('discardChanges'); await flushPromises()
  expect(wrapper.emitted('restored')).toEqual([[live, true]])
})

it('an automatic save without an answer is only sent again when the author asked for nothing', async () => {
  const { flights, answer } = await savingAutomatically(true)
  await answer('lost')
  await vi.advanceTimersByTimeAsync(10_000); await flushPromises()
  expect(kinds(flights)).toEqual(['automatic', 'automatic'])
})

it('the schedule dialog replaces the schedule on screen when it opened, not one an automatic save brought since', async () => {
  const { wrapper, latest, answer } = await savingAutomatically()
  const sent: Record<string, unknown>[] = []
  vi.stubGlobal('fetch', vi.fn(async (_url: string, init?: RequestInit) => {
    sent.push(JSON.parse(String(init?.body)))
    return new Response(JSON.stringify({ code: 'conflict', error: 'The schedule was changed in the meantime.' }), { status: 409 })
  }))
  await wrapper.find('button[aria-label="Article settings"]').trigger('click')
  wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('schedule'); await flushPromises()
  await answer()
  server.post = latest()
  await wrapper.get('input[type="datetime-local"]').setValue('2099-01-01T10:00')
  await wrapper.findAll('.modal-actions button').find(item => item.text() === 'Schedule')!.trigger('click'); await flushPromises()
  expect(sent.map(body => body.expectedScheduleVersion)).toEqual([null])
  expect(notice(wrapper)).toContain('The schedule was changed in the meantime.')
})

it('a newer draft that replaces the page brings a schedule the author has not seen', async () => {
  const { schedule } = scheduledElsewhere()
  const newer = { ...postFixture(documentFixture('Theirs'), '3'), schedule: { ...schedule, savedRevision: '2' } }
  api.getPostDocument.mockResolvedValueOnce(newer)
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  await wrapper.get('.document-actions button.primary').trigger('click'); await flushPromises()
  await wrapper.findComponent({ name: 'PublishDialog' }).findAll('.modal-actions button').find(item => item.text() === 'Publish')!.trigger('click'); await flushPromises()
  expect(wrapper.emitted('restored')).toEqual([[newer, true]])
})

/** The next save finds the session ended. */
function endSession() {
  const save = hoisted.transport
  hoisted.transport = async () => { hoisted.transport = save; throw new SignedOutError() }
}
/** The page's author signs in again in another tab and comes back to this one. */
async function signInAgain() {
  signInAs('7')
  window.dispatchEvent(new Event('focus')); await flushPromises()
}

it.each([['is sent again', false, '2'], ['leaves the schedule alone when more was typed', true, '1']] as const)('Ctrl+S that finds the session ended %s after signing in', async (_, typed, savedRevision) => {
  const { flights, schedule } = scheduledElsewhere()
  endSession()
  const { wrapper, owner } = await mountEditor(markRaw({ ...postFixture(), schedule: { ...schedule } }))
  owner.editMetadata({ summary: 'Unfinished' })
  await press(wrapper)
  expect(wrapper.get('.signed-out-state').text()).toBe('Signed out')
  if (typed) owner.editMetadata({ summary: 'Half a sen' })
  await signInAgain()
  expect(kinds(flights)).toEqual(['explicit'])
  expect(owner.dirty.value).toBe(false)
  expect(schedule.savedRevision).toBe(savedRevision)
  expect(missed(wrapper)).toBe(typed)
})

it('Ctrl+S without an answer whose retry finds the session ended is sent again after signing in', async () => {
  const { flights, schedule } = scheduledElsewhere()
  endSession()
  const ended = hoisted.transport
  hoisted.transport = async () => { hoisted.transport = ended; throw new TypeError('Failed to fetch') }
  const { wrapper, owner } = await mountEditor(markRaw({ ...postFixture(), schedule: { ...schedule } }))
  vi.useFakeTimers()
  owner.editMetadata({ summary: 'Unfinished' })
  await press(wrapper)
  await vi.advanceTimersByTimeAsync(10_000); await flushPromises()
  expect(wrapper.get('.signed-out-state').text()).toBe('Signed out')
  await signInAgain()
  expect(kinds(flights)).toEqual(['explicit'])
  expect(schedule.savedRevision).toBe('2')
})

/**
 * Opens the schedule dialog and confirms it. The server then schedules the draft revision that the request names, or refuses. `sent` lists
 * the requests for a schedule and every save in the order they went out.
 */
async function scheduling(refuses = false) {
  const elsewhere = scheduledElsewhere(), sent: string[] = [], save = hoisted.transport
  elsewhere.schedule.state = 'cancelled'
  hoisted.transport = async flight => { sent.push(flight.mode!.kind); return save(flight) }
  vi.stubGlobal('fetch', vi.fn(async (_url: string, init?: RequestInit) => {
    sent.push('schedule')
    if (refuses) return new Response(JSON.stringify({ code: 'conflict', error: 'Try again later.' }), { status: 409 })
    Object.assign(elsewhere.schedule, { version: '2', state: 'waiting', savedRevision: JSON.parse(String(init?.body)).expectedRevision })
    server.post = { ...elsewhere.latest(), schedule: { ...elsewhere.schedule } }
    return new Response(JSON.stringify(elsewhere.schedule))
  }))
  const mounted = await mountEditor(markRaw(postFixture()))
  async function confirm() {
    await mounted.wrapper.find('button[aria-label="Article settings"]').trigger('click')
    mounted.wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('schedule'); await flushPromises()
    await mounted.wrapper.get('input[type="datetime-local"]').setValue('2099-01-01T10:00')
    await mounted.wrapper.findAll('.modal-actions button').find(item => item.text() === 'Schedule')!.trigger('click'); await flushPromises()
  }
  return { ...elsewhere, ...mounted, sent, confirm }
}
/** Holds back the next read of the post until the returned function is called. */
function heldRead() {
  const held = deferred<void>()
  api.getPostDocument.mockImplementationOnce(async () => { await held.promise; return server.post! })
  return async () => { held.resolve(); await flushPromises(); await flushPromises() }
}

it('Ctrl+S while Schedule checks the saved text is sent after the schedule, and says that it is not scheduled', async () => {
  const { wrapper, owner, sent, schedule, confirm } = await scheduling()
  const read = heldRead()
  await confirm()
  owner.editMetadata({ summary: 'Typed since' })
  await press(wrapper)
  expect(sent).toEqual([])
  await read()
  expect(sent).toEqual(['schedule', 'explicit'])
  expect(schedule.savedRevision).toBe('1')
  expect(owner.dirty.value).toBe(false)
  expect(missed(wrapper)).toBe(true)
})

it('Ctrl+S with nothing typed since Schedule started saves nothing more', async () => {
  const { wrapper, owner, sent, schedule, confirm } = await scheduling()
  const answer = heldAnswer()
  owner.editMetadata({ summary: 'Scheduled' })
  await confirm()
  await press(wrapper)
  await answer()
  expect(sent).toEqual(['explicit', 'schedule'])
  expect(schedule.savedRevision).toBe('2')
  expect(missed(wrapper)).toBe(false)
})

it('Ctrl+S is still sent when the Schedule it waited for is refused', async () => {
  const { wrapper, sent, confirm } = await scheduling(true)
  const read = heldRead()
  await confirm()
  await press(wrapper)
  await read()
  expect(sent).toEqual(['schedule', 'explicit'])
  expect(notice(wrapper)).toContain('Try again later.')
})

it('Ctrl+S is still sent when cancelling the schedule fails while it waits', async () => {
  const { wrapper, owner, sent, schedule, confirm } = await scheduling()
  await confirm()
  expect(notice(wrapper)).toContain('Scheduled')
  owner.editMetadata({ summary: 'Saved automatically' })
  await owner.save({ category: 'journal' }, 'automatic')
  const held = deferred<Response>()
  vi.stubGlobal('fetch', vi.fn(() => held.promise))
  await wrapper.find('button[aria-label="Article settings"]').trigger('click')
  wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('cancel-schedule'); await flushPromises()
  await press(wrapper)
  expect(sent).toEqual(['schedule', 'automatic'])
  held.reject(new TypeError('Failed to fetch')); await flushPromises(); await flushPromises()
  expect(sent).toEqual(['schedule', 'automatic', 'explicit'])
  expect(schedule.savedRevision).toBe('2')
})

/** Ctrl+S got no answer, and the server does not answer its retry at all. */
async function unanswered() {
  const { schedule } = scheduledElsewhere()
  hoisted.transport = async () => { hoisted.transport = () => new Promise(() => {}); throw new TypeError('Failed to fetch') }
  const mounted = await mountEditor(markRaw({ ...postFixture(), schedule: { ...schedule } }))
  vi.useFakeTimers()
  mounted.owner.editMetadata({ summary: 'Unfinished' })
  await press(mounted.wrapper)
  expect(mounted.owner.pendingSave.value?.mode?.kind).toBe('explicit')
  return mounted
}

it('leaving waits a few seconds for the retry of a save without an answer', async () => {
  const { wrapper } = await unanswered()
  const allowed = vi.fn()
  void (wrapper.vm as unknown as { canLeave(): Promise<boolean> }).canLeave().then(allowed)
  await vi.advanceTimersByTimeAsync(2_900); await flushPromises()
  expect(allowed).not.toHaveBeenCalled()
  await vi.advanceTimersByTimeAsync(200); await flushPromises()
  expect(allowed).toHaveBeenCalledExactlyOnceWith(true)
})

it('signing out asks after a few seconds when the server does not answer the retry of a save', async () => {
  const { wrapper } = await unanswered()
  const question = () => wrapper.findAll('.stub-dialog h2').some(title => title.text() === 'Sign out without saving?')
  void (wrapper.vm as unknown as { canSignOut(): Promise<boolean> }).canSignOut()
  await vi.advanceTimersByTimeAsync(2_900); await flushPromises()
  expect(question()).toBe(false)
  await vi.advanceTimersByTimeAsync(200); await flushPromises()
  expect(question()).toBe(true)
})

it('Discard changes during an automatic save does not move the schedule its answer brings', async () => {
  const { wrapper, owner, flights, schedule, answer } = await savingAutomatically()
  vi.mocked(discardPostDraft).mockRejectedValueOnce(new HttpError('Unavailable', 503, 'unavailable'))
  owner.editMetadata({ summary: 'To be discarded' })
  wrapper.findComponent({ name: 'PostPageHeader' }).vm.$emit('discardChanges'); await flushPromises()
  await answer()
  expect(kinds(flights)).toEqual(['automatic', 'explicit'])
  expect(known(flights)).toEqual([undefined, undefined])
  expect(schedule.savedRevision).toBe('1')
})
