/** ManagedPostEditor: when a save the author asked for with Ctrl+S or Save draft goes out, and with which schedule. */
import { expect, it, vi } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import { markRaw } from 'vue'
import { HttpError, SignedOutError } from '../../api/http-error'
import { deferred, postFixture } from '../../composables/visual-post/test-fixtures'
import { hoisted, mountEditor, notice, server, signInAs, waitForAutomaticSave } from './ManagedPostEditor.test-support'
import { missed, scheduledElsewhere, known, press, heldAnswer, savingAutomatically, kinds, endSession, signInAgain, scheduling, heldRead } from './ManagedPostEditor.schedule-support'
// Loaded here, where the mocks below apply, before the helpers mount it.
import './ManagedPostEditor.vue'
vi.mock('../../composables/useAuth', async () => (await import('./ManagedPostEditor.test-support')).mocks.auth)
vi.mock('../../composables/useVisualPostDocument', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.visualDocument(await importOriginal()))
vi.mock('../../api/post-documents', async importOriginal => ({ ...await importOriginal<typeof import('../../api/post-documents')>(), ...(await import('./ManagedPostEditor.test-support')).api }))
vi.mock('../../composables/visual-post/preview', async () => (await import('./ManagedPostEditor.test-support')).mocks.preview)
vi.mock('../../composables/visual-post/refresh', async () => (await import('./ManagedPostEditor.test-support')).mocks.refresh)
vi.mock('../../api/client', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.client(await importOriginal()))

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

it('an automatic save without an answer is only sent again when the author asked for nothing', async () => {
  const { flights, answer } = await savingAutomatically(true)
  await answer('lost')
  await vi.advanceTimersByTimeAsync(10_000); await flushPromises()
  expect(kinds(flights)).toEqual(['automatic', 'automatic'])
})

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
