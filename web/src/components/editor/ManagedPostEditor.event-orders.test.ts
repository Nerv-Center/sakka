/**
 * ManagedPostEditor: random orders of what an author, a second tab, the server and the session do, each checked against the
 * same rules. A failing run names its number, and `only` runs that one again with its steps printed.
 */
import { expect, it, vi } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import { markRaw } from 'vue'
import type { PostDocumentState, PostSchedule, SaveFlight } from '../../editor/visual/save-flight'
import { HttpError, SignedOutError } from '../../api/http-error'
import { discardPostDraft } from '../../api/post-documents'
import { deferred, postFixture } from '../../composables/visual-post/test-fixtures'
import { api, auth, hoisted, mountEditor, people } from './ManagedPostEditor.test-support'
import { missed, press } from './ManagedPostEditor.schedule-support'
// Loaded here, where the mocks below apply, before the helpers mount it.
import './ManagedPostEditor.vue'
vi.mock('../../composables/useAuth', async () => (await import('./ManagedPostEditor.test-support')).mocks.auth)
vi.mock('../../composables/useVisualPostDocument', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.visualDocument(await importOriginal()))
vi.mock('../../api/post-documents', async importOriginal => ({ ...await importOriginal<typeof import('../../api/post-documents')>(), ...(await import('./ManagedPostEditor.test-support')).api }))
vi.mock('../../composables/visual-post/preview', async () => (await import('./ManagedPostEditor.test-support')).mocks.preview)
vi.mock('../../composables/visual-post/refresh', async () => (await import('./ManagedPostEditor.test-support')).mocks.refresh)
vi.mock('../../api/client', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.client(await importOriginal()))

const FIRST = 0, RUNS = 150, STEPS = 14
/** The number of one run to repeat on its own. */
const only: number | undefined = undefined

/** A repeatable sequence of numbers from 0 up to 1 (mulberry32). */
function numbers(seed: number) {
  return () => {
    seed = seed + 0x6D2B79F5 | 0
    let value = Math.imul(seed ^ seed >>> 15, 1 | seed)
    value = value + Math.imul(value ^ value >>> 7, 61 | value) ^ value
    return ((value ^ value >>> 14) >>> 0) / 4294967296
  }
}
type Outcome = 'answered' | 'lost' | 'storedWithoutAnswer' | 'refused' | 'signedOut'
/** One request held at the server until the run answers it. */
type Held = { name: string; kind: 'save' | 'action' | 'other'; answer: (outcome: Outcome) => Promise<void> }

/** The parts of the server that saves, schedules and publications touch, with one schedule, and with a receipt for each save. */
function createServer(log: (line: string) => void) {
  const held: Held[] = [], faults: string[] = [], receipts = new Map<string, PostDocumentState>()
  /** Every text the author asked to save, publish or schedule, in order, and the schedule versions the page showed then. */
  const asked: string[] = [], seen = new Set<string | null>()
  const texts = new Map<string, string>([['1', '']])
  let state = postFixture(), schedule: PostSchedule | null = null, signedIn = true, version = 0, puts = 0
  const summary = (flight: SaveFlight) => flight.requested.document.metadata.summary
  const snapshot = (): PostDocumentState => ({ ...state, schedule: schedule && { ...schedule } })
  /**
   * A save and an action of the author must not overlap: the save can remove the draft version that the action names.
   * `refuse` answers false for a request that the server has stored before, which gets its first answer again.
   */
  function hold<T>(name: string, kind: 'save' | 'action' | 'other', run: () => T, refuse = () => true): Promise<T> {
    const clash = kind !== 'other' && held.find(other => other.kind !== 'other' && other.kind !== kind)
    if (clash) faults.push(`${name} went out while ${clash.name} was running`)
    const reply = deferred<T>()
    const entry: Held = { name, kind, answer: async outcome => {
      held.splice(held.indexOf(entry), 1)
      log(`${name}: ${outcome}`)
      if (!signedIn || outcome === 'signedOut') { signedIn = false; reply.reject(new SignedOutError()) }
      else if (outcome === 'lost') reply.reject(new TypeError('Failed to fetch'))
      else if (outcome === 'refused' && refuse()) reply.reject(new HttpError('Refused', 422, 'refused'))
      else {
        try { const value = run(); if (outcome === 'storedWithoutAnswer') reply.reject(new TypeError('Failed to fetch')); else reply.resolve(value) }
        catch (reason) { reply.reject(reason) }
      }
      await flushPromises(); await flushPromises()
    } }
    held.push(entry)
    return reply.promise
  }
  function save(flight: SaveFlight) {
    const known = receipts.get(flight.requestId)
    if (known) return known
    if (flight.expectedRevision !== state.draftRevision) throw new HttpError('Draft changed', 409, 'conflict')
    const changed = JSON.stringify(flight.requested.document) !== JSON.stringify(state.document)
    const draftRevision = changed ? String(Number(state.draftRevision) + 1) : state.draftRevision
    state = { ...postFixture(flight.requested.document, draftRevision), publishedRevision: state.publishedRevision }
    texts.set(draftRevision, summary(flight))
    if (flight.mode?.kind === 'explicit' && schedule?.state === 'waiting' && flight.mode.expectedScheduleVersion === schedule.version) {
      schedule = { ...schedule, savedRevision: draftRevision }
      if (!asked.includes(summary(flight))) faults.push(`the schedule got "${summary(flight)}", which nobody asked to save`)
    }
    const answer = snapshot()
    receipts.set(flight.requestId, answer)
    return answer
  }
  function put(revision: string) { version++; puts++; schedule = { version: String(version), savedRevision: revision, state: 'waiting', dueAt: '2099-01-01T09:00:00.000Z', operationId: null }; return { ...schedule } }
  const refused = () => { throw new HttpError('The schedule was changed in the meantime.', 409, 'conflict') }
  return {
    held, faults, asked, seen, explicit: new Set<string>(), signOuts: 0,
    /** Explicit saves that were refused, which the page says. */
    refusals: 0,
    /** How often a schedule was set, here or in another tab. */
    get puts() { return puts },
    get signedIn() { return signedIn }, signIn() { signedIn = true },
    post: snapshot, scheduled: () => schedule?.state === 'waiting' ? texts.get(schedule.savedRevision) : undefined,
    transport(flight: SaveFlight) {
      const kind = flight.mode?.kind, version = flight.mode?.expectedScheduleVersion ?? null
      if (kind === 'explicit') {
        this.explicit.add(flight.requestId)
        if (version !== null && !seen.has(version)) faults.push(`a save names schedule ${version}, which the page did not show when the author asked`)
      }
      return hold(`save ${kind} "${summary(flight)}" for schedule ${version ?? 'none'}`, 'save', () => save(flight), () => {
        if (receipts.has(flight.requestId)) return false
        if (kind === 'explicit') this.refusals++
        return true
      })
    },
    read: () => hold('read', 'other', snapshot),
    publish: (_post: string, revision: string) => hold(`publish ${revision}`, 'action', () => {
      if (revision !== state.draftRevision) throw new HttpError('Draft changed', 409, 'conflict')
      state = { ...state, publishedRevision: revision }
      if (schedule) schedule = { ...schedule, version: String(++version), state: 'cancelled' }
      return { id: 'operation', status: 'succeeded', revision: 2, details: null }
    }),
    remove: () => hold('delete', 'action', () => { throw new HttpError('Busy', 409, 'busy') }),
    discard: () => hold('discard', 'action', () => { throw new HttpError('Unavailable', 503, 'unavailable') }),
    fetch: (_url: string, init?: RequestInit) => {
      const body = JSON.parse(String(init?.body)) as { expectedRevision: string; expectedScheduleVersion: string | null }
      const current = () => schedule?.state === 'waiting' ? schedule.version : null
      if (init?.method === 'DELETE') return hold('cancel', 'action', () => {
        if (body.expectedScheduleVersion !== current()) refused()
        schedule = { ...schedule!, version: String(++version), state: 'cancelled' }
        return new Response(JSON.stringify(schedule))
      })
      return hold(`schedule ${body.expectedRevision}`, 'action', () => {
        if (body.expectedRevision !== state.draftRevision || (schedule && body.expectedScheduleVersion !== schedule.version)) refused()
        return new Response(JSON.stringify(put(body.expectedRevision)))
      })
    },
    /** A second tab schedules the draft that the server holds. */
    scheduleElsewhere() { if (signedIn) { log('another tab schedules'); put(state.draftRevision) } },
  }
}

async function play(seed: number, print: boolean) {
  const next = numbers(seed), steps: string[] = [], log = (line: string) => { steps.push(line); if (print) console.info(line) }
  const pick = <T,>(values: readonly T[]) => values[Math.floor(next() * values.length)]!
  const remote = createServer(log)
  if (next() < 0.6) remote.scheduleElsewhere()
  hoisted.transport = flight => remote.transport(flight)
  vi.stubGlobal('fetch', vi.fn(remote.fetch))
  vi.stubGlobal('confirm', vi.fn(() => true))
  api.publishPostDocument.mockImplementation(remote.publish as never)
  api.deletePostDocument.mockImplementation(remote.remove)
  vi.mocked(discardPostDraft).mockImplementation(remote.discard as never)
  auth.currentUser = async () => remote.signedIn ? people[7]! : null
  const { wrapper, owner } = await mountEditor(markRaw(remote.post()))
  api.getPostDocument.mockImplementation(remote.read)
  vi.useFakeTimers()
  /** Presses a button in Article settings, which are disabled while a request runs. */
  const settings = async (event: string) => {
    await wrapper.find('button[aria-label="Article settings"]').trigger('click')
    const dialog = wrapper.findComponent({ name: 'ManagedArticleSettings' })
    if (dialog.props('busy')) return
    log(`presses ${event}`); dialog.vm.$emit(event); await flushPromises()
  }
  const text = () => owner.session.snapshot().document.metadata.summary
  let typed = 0
  /** The text the author asked to save last, and how often a schedule had been set by then. */
  let last: { text: string; puts: number; refusals: number } | undefined, presses = 0
  const ask = () => { presses++; remote.asked.push(text()); remote.seen.add(owner.knownSchedule() ?? null) }
  const act = {
    type: async () => { owner.editMetadata({ summary: `text ${++typed}` }); log(`types "text ${typed}"`) },
    save: async () => { log('presses Ctrl+S'); ask(); last = { text: text(), puts: remote.puts, refusals: remote.refusals }; await press(wrapper) },
    wait: async () => { log('waits'); await vi.advanceTimersByTimeAsync(pick([500, 3_000, 10_000])); await flushPromises() },
    answer: async () => {
      if (!remote.held.length) return
      const outcome = pick(['answered', 'answered', 'answered', 'lost', 'storedWithoutAnswer', 'refused', 'signedOut'] as const)
      if (outcome === 'signedOut') remote.signOuts++
      await pick(remote.held).answer(outcome)
    },
    elsewhere: async () => remote.scheduleElsewhere(),
    signIn: async () => { if (remote.signedIn) return; log('signs in again'); remote.signIn(); window.dispatchEvent(new Event('focus')); await flushPromises() },
    publish: async () => {
      const button = wrapper.get('.document-actions button.primary')
      if (button.attributes('disabled') !== undefined || button.attributes('aria-disabled') === 'true') return
      await button.trigger('click'); await flushPromises()
      const dialog = wrapper.findComponent({ name: 'PublishDialog' })
      if (!dialog.exists() || dialog.props('busy')) return
      log('publishes'); ask()
      await dialog.findAll('.modal-actions button').find(item => item.text().startsWith('Publish'))!.trigger('click'); await flushPromises()
    },
    schedule: async () => {
      await settings('schedule')
      const button = wrapper.findAll('.modal-actions button').find(item => item.text() === 'Schedule')
      if (!button || wrapper.findComponent({ name: 'ScheduleDialog' }).props('busy')) return
      log('confirms the schedule'); ask()
      await wrapper.get('input[type="datetime-local"]').setValue('2099-01-01T10:00')
      await button.trigger('click'); await flushPromises()
    },
    cancel: () => settings('cancel-schedule'),
    delete: () => settings('delete'),
    discard: async () => { log('discards changes'); presses++; wrapper.findComponent({ name: 'PostPageHeader' }).vm.$emit('discardChanges'); await flushPromises() },
    retry: async () => {
      const button = wrapper.findComponent({ name: 'ManagedEditorNotice' }).findAll('button').find(item => item.text() === 'Retry')
      if (button && button.attributes('disabled') === undefined) { log('presses Retry'); ask(); await button.trigger('click'); await flushPromises() }
    },
  }
  const likely = ['type', 'type', 'type', 'save', 'save', 'save', 'wait', 'wait', 'answer', 'answer', 'answer', 'answer', 'signIn', 'elsewhere', 'publish', 'schedule', 'cancel', 'delete', 'discard', 'retry'] as const
  for (let step = 0; step < STEPS; step++) await act[pick(likely)]()
  // Everything comes to rest: the author is back, every request gets its answer, and the timers run.
  log('-- to rest')
  for (let round = 0; round < 40; round++) {
    remote.signIn(); window.dispatchEvent(new Event('focus')); await flushPromises()
    for (let answered = 0; remote.held.length && answered < 20; answered++) await remote.held[0]!.answer('answered')
    await vi.advanceTimersByTimeAsync(5_000); await flushPromises()
    if (!remote.held.length && round > 20) break
  }
  return { wrapper, owner, remote, steps, last, presses, text: text() }
}

const runs = only === undefined ? Array.from({ length: RUNS }, (_, index) => FIRST + index) : [only]
it('keeps every rule in random orders of events', async () => {
  const broken: string[] = []
  for (const seed of runs) {
    const { wrapper, owner, remote, steps, last, presses, text } = await play(seed, only !== undefined).catch((cause: unknown) => { throw new Error(`run ${seed} stopped`, { cause }) })
    const faults = [...remote.faults]
    if (remote.held.length) faults.push(`requests never end: ${remote.held.map(entry => entry.name).join(', ')}`)
    const stopped = owner.conflict.value || !!owner.failure.value
    if (!stopped && owner.dirty.value) faults.push('text is not saved and the page does not say so')
    if (owner.conflict.value) faults.push('conflict with a draft that only this tab writes')
    const scheduled = remote.scheduled()
    // Older than the text of the last Ctrl+S, unless that save was refused, or another tab scheduled later and newer text was typed.
    const behind = !!last && scheduled !== undefined && remote.asked.lastIndexOf(scheduled) < remote.asked.lastIndexOf(last.text)
      && last.refusals === remote.refusals && (last.text === text || last.puts === remote.puts)
    if (!stopped && behind && !missed(wrapper)) faults.push(`the schedule has "${scheduled}", the author saved "${last?.text}", and the page does not say so`)
    if (remote.explicit.size > presses + remote.signOuts) faults.push(`${remote.explicit.size} saves for ${presses} presses`)
    if (faults.length) broken.push(`run ${seed}: ${faults.join('; ')}\n  ${steps.join('\n  ')}`)
    vi.useRealTimers(); wrapper.unmount(); vi.unstubAllGlobals()
  }
  expect(broken.slice(0, 3).join('\n\n'), `${broken.length} of ${runs.length} runs`).toBe('')
}, 120_000)
