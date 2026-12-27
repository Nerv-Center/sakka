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
import { deferred, ids, memoryStorage, postFixture } from '../../composables/visual-post/test-fixtures'
import { api, auth, hoisted, mountEditor, people, postKey } from './ManagedPostEditor.test-support'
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
/** One request held at the server until the run answers it. `carryOut` has the server do it now and answer later. */
type Held = { name: string; kind: 'save' | 'action' | 'other'; carryOut: () => void; answer: (outcome: Outcome) => Promise<void> }

/** The parts of the server that saves, schedules and publications touch, with one schedule, and with a receipt for each save. */
function createServer(log: (line: string) => void) {
  const held: Held[] = [], faults: string[] = [], receipts = new Map<string, PostDocumentState>()
  /** Every text the author asked to save, publish or schedule, in order, and the schedule versions the page showed then. */
  const asked: string[] = [], seen = new Set<string | null>()
  const texts = new Map<string, string>([['1', '']])
  /** The texts of the explicit saves that the server stored. */
  const stored: string[] = []
  let state = postFixture(), schedule: PostSchedule | null = null, signedIn = true, version = 0, puts = 0, edits = 0
  /** The build of the last publish, with the version of the schedule that it replaces when it succeeds. */
  let build: { status: 'queued' | 'succeeded' | 'failed'; revision: string; replaces: string | undefined } | undefined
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
    let done: { value: T } | { reason: unknown } | undefined
    const carryOut = () => {
      if (done || !signedIn) return
      log(`${name}: carried out`)
      try { done = { value: run() } } catch (reason) { done = { reason } }
    }
    const entry: Held = { name, kind, carryOut, answer: async outcome => {
      held.splice(held.indexOf(entry), 1)
      log(`${name}: ${outcome}`)
      if (done) {
        if (outcome === 'lost' || outcome === 'storedWithoutAnswer') reply.reject(new TypeError('Failed to fetch'))
        else if ('value' in done) reply.resolve(done.value)
        else reply.reject(done.reason)
      } else if (!signedIn || outcome === 'signedOut') { signedIn = false; reply.reject(new SignedOutError()) }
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
    state = { ...state, ...postFixture(flight.requested.document, draftRevision), location: state.location, publishedRevision: state.publishedRevision }
    texts.set(draftRevision, summary(flight))
    if (flight.mode?.kind === 'explicit') stored.push(summary(flight))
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
    held, faults, asked, seen, stored, explicit: new Set<string>(),
    /** What lets one request for a save go out as two: the end of a session, and a conflict that the author settles. */
    repeats: 0,
    /** Explicit saves that were refused, which the page says. */
    refusals: 0,
    /** How often a schedule was set, here or in another tab. */
    get puts() { return puts },
    /** How often another tab changed the draft. */
    get edits() { return edits },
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
      build = { status: 'queued', revision, replaces: schedule?.state === 'waiting' ? schedule.version : undefined }
      return { id: 'operation', status: 'queued', revision: 2, details: null }
    }),
    /** The server finishes the build that waits. Only one that succeeds cancels the schedule. */
    build(status: 'succeeded' | 'failed') {
      if (build?.status !== 'queued') return
      log(`the build has ${status}`); build.status = status
      if (status === 'failed') return
      state = { ...state, publishedRevision: build.revision }
      if (schedule && schedule.version === build.replaces) schedule = { ...schedule, version: String(++version), state: 'cancelled' }
    },
    move: (_post: string, revision: string, category: string, slug: string) => hold(`move to ${slug}`, 'action', () => {
      if (revision !== state.draftRevision) throw new HttpError('Draft changed', 409, 'conflict')
      state = { ...state, location: { space: 'blog', category, slug } }
      return snapshot()
    }),
    compare: () => hold('compare', 'other', () => ({})),
    remove: () => hold('delete', 'action', () => { throw new HttpError('Busy', 409, 'busy') }),
    discard: () => hold('discard', 'action', () => { throw new HttpError('Unavailable', 503, 'unavailable') }),
    fetch: (_url: string, init?: RequestInit) => {
      if (init?.body === undefined) return hold('status', 'other', () => new Response(JSON.stringify({ id: 'operation', status: build!.status, revision: 2, details: null })))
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
    /** An earlier visit asked for this save. The server has stored it when `arrived`, and the page never got the answer. */
    earlier(flight: SaveFlight, arrived: boolean) {
      if (flight.mode?.kind === 'explicit') { this.explicit.add(flight.requestId); asked.push(summary(flight)); seen.add(flight.mode.expectedScheduleVersion ?? null) }
      if (arrived) save(flight)
    },
    /** A second tab saves a text of its own. */
    editElsewhere() {
      if (!signedIn) return
      log('another tab changes the draft'); edits++
      const draftRevision = String(Number(state.draftRevision) + 1), { document } = state
      state = { ...state, draftRevision, document: { ...document, metadata: { ...document.metadata, summary: `other text ${edits}` } } }
      texts.set(draftRevision, `other text ${edits}`)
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
  let typed = 0, presses = 0, moves = 0
  const storage = memoryStorage()
  hoisted.storage = () => storage
  if (next() < 0.4) {
    // An earlier visit left text in this browser, at times with a save that got no answer.
    const { document, schedule } = remote.post(), way = pick(['not sent', 'not arrived', 'stored'] as const), kind = pick(['automatic', 'explicit'] as const)
    const snapshot = { revision: 3, document: { ...document, metadata: { ...document.metadata, summary: `text ${++typed}` } } }
    const flight: SaveFlight = { requestId: ids.request, target: { kind: 'post', postId: ids.post }, requested: snapshot, expectedRevision: '1',
      mode: { kind, editSession: 'earlier-visit', ...(kind === 'explicit' && schedule ? { expectedScheduleVersion: schedule.version } : {}) } }
    // Text typed after that save.
    const later = way !== 'not sent' && next() < 0.5
      ? { revision: 4, document: { ...document, metadata: { ...document.metadata, summary: `text ${++typed}` } } } : snapshot
    log(`opens a copy of "text ${typed}", ${way === 'not sent' ? way : `${kind} save of "text 1" ${way}`}`)
    void storage.write(postKey, { version: 1, baseRevision: '1', snapshot: later }, way === 'not sent' ? undefined : { kind: 'begin', flight })
    if (way !== 'not sent') { remote.earlier(flight, way === 'stored'); if (kind === 'explicit') presses++ }
    if (next() < 0.3) remote.editElsewhere()
  }
  hoisted.transport = flight => remote.transport(flight)
  vi.stubGlobal('fetch', vi.fn(remote.fetch))
  vi.stubGlobal('confirm', vi.fn(() => true))
  api.publishPostDocument.mockImplementation(remote.publish as never)
  api.deletePostDocument.mockImplementation(remote.remove)
  vi.mocked(discardPostDraft).mockImplementation(remote.discard as never)
  auth.currentUser = async () => remote.signedIn ? people[7]! : null
  /** The draft version that the page opened. */
  const opened = Number(remote.post().draftRevision)
  const { wrapper, owner } = await mountEditor(markRaw(remote.post()))
  api.getPostDocument.mockImplementation(remote.read)
  api.movePostDocument.mockImplementation(remote.move)
  api.getLiveComparison.mockImplementation(remote.compare)
  vi.useFakeTimers()
  /** Presses a button in Article settings, which are disabled while a request runs. */
  const settings = async (event: string, ...values: unknown[]) => {
    await wrapper.find('button[aria-label="Article settings"]').trigger('click')
    const dialog = wrapper.findComponent({ name: 'ManagedArticleSettings' })
    if (dialog.props('busy')) return
    log(`presses ${event}`); presses++; dialog.vm.$emit(event, ...values); await flushPromises()
  }
  const offers = (name: string) => wrapper.findComponent({ name: 'ManagedEditorNotice' }).findAll('button').some(item => item.text() === name)
  const text = () => owner.session.snapshot().document.metadata.summary
  const page = wrapper.vm as unknown as { canLeave(): Promise<boolean>; canSignOut(): Promise<boolean> }
  /** The text the author asked to save last, and how often a schedule had been set by then. */
  let last: { text: string; puts: number; refusals: number; edits: number } | undefined
  const ask = () => { presses++; remote.asked.push(text()); remote.seen.add(owner.knownSchedule() ?? null) }
  const act = {
    type: async () => { owner.editMetadata({ summary: `text ${++typed}` }); log(`types "text ${typed}"`) },
    save: async () => { log('presses Ctrl+S'); ask(); last = { text: text(), puts: remote.puts, refusals: remote.refusals, edits: remote.edits }; await press(wrapper)
      if (remote.held.length || !remote.signedIn || owner.busy.value || wrapper.find('.signed-out-state').exists()) return
      // Nothing runs that the save could wait for.
      if (owner.pendingSave.value) remote.faults.push('Ctrl+S does not send the save without an answer')
      else if (owner.conflict.value && !owner.failure.value) remote.faults.push('Ctrl+S says nothing about the newer draft')
    },
    wait: async () => { log('waits'); await vi.advanceTimersByTimeAsync(pick([500, 3_000, 10_000])); await flushPromises() },
    answer: async () => {
      if (!remote.held.length) return
      const outcome = pick(['answered', 'answered', 'answered', 'lost', 'storedWithoutAnswer', 'refused', 'signedOut'] as const)
      if (outcome === 'signedOut') remote.repeats++
      await pick(remote.held).answer(outcome)
    },
    carryOut: async () => { if (remote.held.length) pick(remote.held).carryOut() },
    build: async () => remote.build(pick(['succeeded', 'failed'])),
    elsewhere: async () => remote.scheduleElsewhere(),
    edit: async () => remote.editElsewhere(),
    keep: async () => {
      if (!offers('Keep my changes')) return
      log('keeps the changes'); remote.repeats++; wrapper.findComponent({ name: 'ManagedEditorNotice' }).vm.$emit('keep'); await flushPromises()
    },
    move: () => settings('apply', { location: { category: 'journal', slug: `address-${++moves}` }, metadata: {} }),
    compare: async () => { log('presses View changes'); presses++; wrapper.findComponent({ name: 'PostPageHeader' }).vm.$emit('viewChanges'); await flushPromises() },
    leave: async () => { log('starts to leave, then stays'); void page.canLeave(); await flushPromises() },
    signOut: async () => {
      log('starts to sign out, then stays'); void page.canSignOut(); await flushPromises()
      await vi.advanceTimersByTimeAsync(3_000); await flushPromises()
      await wrapper.findAll('.stub-dialog button').find(item => item.text() === 'Stay')?.trigger('click'); await flushPromises()
    },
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
  const likely = ['type', 'type', 'type', 'type', 'save', 'save', 'save', 'save', 'wait', 'wait', 'answer', 'answer', 'answer', 'answer', 'answer', 'answer', 'carryOut', 'signIn', 'elsewhere',
    'publish', 'build', 'build', 'schedule', 'cancel', 'delete', 'discard', 'retry', 'edit', 'keep', 'move', 'compare', 'leave', 'signOut'] as const
  /** Whether the page has opened a newer draft anew, which ends this one. */
  const reopened = () => !!wrapper.emitted('restored')
  // Some runs are short, so that what the page does with the text it opened is not covered up by what comes later.
  const length = next() < 0.3 ? 3 : STEPS
  for (let step = 0; step < length && !reopened(); step++) await act[pick(likely)]()
  /** The text of the copy in this browser. */
  const copied = async () => (await storage.read(postKey) as { snapshot: { document: { metadata: { summary: string } } } } | undefined)?.snapshot.document.metadata.summary
  if (!reopened()) {
    // The page writes the copy a moment after the last change, also while a save waits for its answer.
    await vi.advanceTimersByTimeAsync(200); await flushPromises()
    if (!reopened() && owner.dirty.value && await copied() !== text()) remote.faults.push('text that is not saved is not in the browser copy either')
  }
  // Everything comes to rest: the author is back, every request gets its answer, and the timers run.
  log('-- to rest')
  for (let round = 0; round < 40 && !reopened(); round++) {
    remote.signIn(); window.dispatchEvent(new Event('focus')); await flushPromises()
    if (round === 5) remote.build(pick(['succeeded', 'failed']))
    // Only these saves without an answer wait for the author.
    if (owner.pendingSave.value && (owner.conflict.value || owner.recoveredUntouched.value)) await act.save(); else await act.keep()
    for (let answered = 0; remote.held.length && answered < 20; answered++) await remote.held[0]!.answer('answered')
    await vi.advanceTimersByTimeAsync(5_000); await flushPromises()
    if (!remote.held.length && round > 20) break
  }
  return { wrapper, owner, remote, steps, last: reopened() ? undefined : last, presses, text: text(), reopened: reopened(), opened }
}

const runs = only === undefined ? Array.from({ length: RUNS }, (_, index) => FIRST + index) : [only]
it('keeps every rule in random orders of events', async () => {
  const broken: string[] = []
  for (const seed of runs) {
    const { wrapper, owner, remote, steps, last, presses, text, reopened, opened } = await play(seed, only !== undefined).catch((cause: unknown) => { throw new Error(`run ${seed} stopped`, { cause }) })
    const faults = [...remote.faults]
    if (remote.held.length && !reopened) faults.push(`requests never end: ${remote.held.map(entry => entry.name).join(', ')}`)
    const stopped = owner.conflict.value || !!owner.failure.value
    // The page says that a copy was restored, and sends it once the author has touched or kept it.
    if (!stopped && owner.dirty.value && !(owner.recovered.value && owner.recoveredUntouched.value)) faults.push('text is not saved and the page does not say so')
    if (owner.conflict.value) faults.push('Keep my changes does not settle the conflict')
    if (Number(owner.saved.value!.draftRevision) < opened && wrapper.find('.save-status').text() === 'Saved') faults.push('the page says Saved, and has seen a newer draft')
    if (owner.pendingSave.value) faults.push('a save without an answer is never settled')
    if (owner.recoveryOutcome.value.error || owner.failure.value?.detail?.startsWith('Recovery')) faults.push('the copy in this browser stops a save')
    const scheduled = remote.scheduled(), { draftRevision, schedule } = remote.post()
    // What another tab did since the last answer, the page learns with the next one.
    const { value: known } = owner.saved, current = known?.draftRevision === draftRevision && known.schedule?.version === schedule?.version
    // Older than the text of the last Ctrl+S, unless that save was refused, another tab changed the draft later, or it scheduled later and newer text was typed.
    const behind = !!last && scheduled !== undefined && remote.asked.lastIndexOf(scheduled) < remote.asked.lastIndexOf(last.text)
      && last.refusals === remote.refusals && last.edits === remote.edits && (last.text === text || last.puts === remote.puts)
    // A text typed later includes it, since every text here replaces the one before.
    const number = (value: string) => Number(value.split(' ').at(-1) || 0)
    if (!stopped && last && last.refusals === remote.refusals && !remote.stored.some(value => number(value) >= number(last.text))) faults.push(`the save of "${last.text}" never went out`)
    if (!stopped && current && behind && !missed(wrapper)) faults.push(`the schedule has "${scheduled}", the author saved "${last?.text}", and the page does not say so`)
    const outdated = schedule?.state === 'waiting' && schedule.savedRevision !== draftRevision
    if (!stopped && !reopened && current && outdated && !missed(wrapper)) faults.push(`the schedule has "${scheduled}" instead of the saved draft, and the page does not say so`)
    if (!reopened && current && !outdated && missed(wrapper)) faults.push('the page says that the schedule lacks changes, and it does not')
    if (remote.explicit.size > presses + remote.repeats) faults.push(`${remote.explicit.size} saves for ${presses} presses`)
    if (faults.length) broken.push(`run ${seed}: ${faults.join('; ')}\n  ${steps.join('\n  ')}`)
    vi.useRealTimers(); wrapper.unmount(); vi.unstubAllGlobals()
  }
  expect(broken.slice(0, 3).join('\n\n'), `${broken.length} of ${runs.length} runs`).toBe('')
}, 120_000)
