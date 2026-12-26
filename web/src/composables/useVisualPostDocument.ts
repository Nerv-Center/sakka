/**
 * Managed article ownership, durable recovery and captured saves. Views never own persistence state.
 * The browser keeps a copy of the article only while it differs from the server or a save is pending.
 */
import { computed, readonly, ref, shallowRef, watch } from 'vue'
import { saveDocumentFlight } from '../api/post-documents'
import { createSourceSession } from '../editor/visual/source-session'
import { createRecoveryStore, RecoveryError, same, type RecoveryKey, type RecoveryOutcome, type RecoveryStore, type SourceTarget } from '../editor/visual/recovery'
import { RECOVERY_PURGE_CHANNEL } from '../editor/visual/recovery-purge'
import { createSaveFlightHandler, scheduleLacksDraft, type PostDocumentState, type PostSchedule, type SaveCreationContext, type SaveFlight, type SaveKind, type SaveMode, type SaveResult } from '../editor/visual/save-flight'
import type { DocumentDraft, PostEditableMetadata, RawSelection } from '../editor/visual/document-types'
import { toErrorMessage } from '../utils/error'
import type { Gate } from './visual-post/session-gate'

/** `editSession` names one edit session; every save of this owner carries it. Every save passes `gate`. */
/**
 * `restoreCopyKey` runs before each browser copy is written. A post opened from a file puts back the salt its draft
 * id is derived from, which a sign-out in another tab removes; it answers false when the copy would not be found
 * again, and the copy then counts as kept in this tab only.
 * `scheduleUnseen`: the writer has not seen the schedule of `initial`.
 */
export type VisualPostOptions = { userId: string; editSession: string; space: string; target: SourceTarget; initial?: PostDocumentState; document?: DocumentDraft;
  recovery?: RecoveryStore; transport?: (flight: SaveFlight) => Promise<PostDocumentState>; gate: Gate; restoreCopyKey?: () => boolean; scheduleUnseen?: boolean }
export type VisualPostDocument = Awaited<ReturnType<typeof useVisualPostDocument>>
/** Why the last save or edit failed. `detail` carries the server's own message for `server`. */
export type OwnerFailure = { code: 'unconfirmed' | 'transport' | 'conflict' | 'address_in_use' | 'signed_out' | 'unresolved' | 'recovery' | 'field' | 'server'; detail?: string }
/** Opening an article that belongs to another space. */
export class ArticleScopeError extends Error { constructor() { super('Article scope changed. Reopen the article.') } }
export function emptyArticle(byline = '', visibility = 'public'): DocumentDraft {
  return { frontmatter: { raw: '', bodySeparator: '' }, body: '', tableSources: [],
    metadata: { title: '', summary: '', byline, tags: [], draft: true, date: new Date().toISOString().slice(0, 10), publishAt: null,
      visibility, sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null } }
}
export async function useVisualPostDocument(options: VisualPostOptions) {
  const recovery = options.recovery ?? createRecoveryStore()
  const key = { userId: options.userId, space: options.space, target: options.target }
  recovery.setScope(key)
  if (options.initial && (options.initial.location.space !== options.space || options.target.kind !== 'post' || options.initial.postId !== options.target.postId)) throw new ArticleScopeError()
  const restored = await recovery.readRecovery(key)
  // What the server holds: the saved draft, or the file a post was opened from. A new draft starts from `options.document`.
  const base = options.initial?.document ?? options.document ?? emptyArticle()
  // A copy equal to it has nothing to restore. Its revision still starts the session, so later copies stay newer.
  const stale = !!restored.record && !restored.record.pendingSave && same(restored.record.snapshot.document, base)
  const left = stale ? await recovery.removeRecovery(key, restored.record!.snapshot.revision).catch(() => undefined) : undefined
  const reported = stale ? undefined : restored.record
  const initial = restored.record?.snapshot ?? { revision: 0, document: base }
  const session = createSourceSession(initial.document, initial.revision)
  const snapshot = shallowRef(session.snapshot()), saved = shallowRef(options.initial)
  const target = shallowRef<SourceTarget>({ ...options.target }), busy = ref(false), failure = shallowRef<OwnerFailure | null>(null)
  const recovered = ref(!!reported), conflict = ref(!!reported && !!options.initial && reported.baseRevision !== options.initial.draftRevision)
  /** A restored copy no one has edited or chosen to keep yet: the page must not send it on its own. */
  const recoveredUntouched = ref(!!reported)
  const recoveryOutcome = shallowRef<RecoveryOutcome>(restored.outcome), pendingSave = shallowRef(restored.record?.pendingSave)
  /** The version of the schedule the writer has seen. An explicit save moves only that one to its text. */
  let knownSchedule: string | null = options.scheduleUnseen ? null : options.initial?.schedule?.version ?? null
  /** Raised with each state that a save or action of this tab brought. */
  let changes = 0
  /** Whether a schedule waits to publish the post with older text than the saved draft. The page says so, and the writer then knows that schedule. */
  const scheduleOutdated = ref(false)
  /** `state`: the one the schedule came with. A read can see the draft of a save whose answer is not here yet, which `saved` does not have. */
  function compareSchedule(state: PostDocumentState) {
    scheduleOutdated.value = scheduleLacksDraft(state)
    if (scheduleOutdated.value) knownSchedule = state.schedule!.version
  }
  if (options.initial) compareSchedule(options.initial)
  /** The newest draft version that the page has read or saved. */
  let newest = options.initial?.draftRevision
  function seen(revision: string) { if (newest === undefined || BigInt(revision) > BigInt(newest)) newest = revision }
  const recoveryCurrent = ref(restored.outcome.saved)
  const dirty = computed(() => !same(snapshot.value.document, saved.value?.document ?? base))
  /** Set by a successful discard until the next edit: nothing may write or send the discarded text. */
  const discarded = ref(false)
  /** Set by `stopRecovery`: this owner writes no browser copy again. */
  let stopped = false
  let disposed = false, writeTimer: ReturnType<typeof setTimeout> | undefined, acknowledged: PostDocumentState | undefined
  /** Whether a copy this owner restored or wrote may still be stored; a clean state removes it. */
  let wroteCopy = !!restored.record && !(stale && left?.saved)
  /** When this owner last got its copy into browser storage (`Date.now()`); null while it has put none there. */
  const copiedAt = ref<number | null>(null)
  /** Revision of the last copy this owner's own write got into storage, removed when a later write failed. */
  let lastStored = wroteCopy ? restored.record?.snapshot.revision : undefined
  const handler = createSaveFlightHandler({ session, recovery, key, requireCreationContext: true,
    baseRevision: reported?.baseRevision ?? options.initial?.draftRevision ?? null,
    transport: async flight => {
      const send = options.transport ?? (flight => saveDocumentFlight(options.space, flight))
      const state = await options.gate(() => send(flight)); acknowledged = state; return state
    } })
  function syncRequest() { if (!disposed && !stopped) { const state = handler.state(); target.value = state.key.target; pendingSave.value = state.pending ?? pendingSave.value } }
  async function flushRecovery(): Promise<RecoveryOutcome> {
    if (writeTimer !== undefined) clearTimeout(writeTimer)
    writeTimer = undefined
    if (disposed || discarded.value || stopped) return recoveryOutcome.value
    const state = handler.state(), captured = session.snapshot()
    if (!dirty.value && !state.pending && !pendingSave.value) return removeStored(state.key)
    if (options.restoreCopyKey && !options.restoreCopyKey()) {
      // Written now, the copy would sit under a key that opening the post again no longer derives; the text stays in this tab.
      const outcome: RecoveryOutcome = { operation: 'save', saved: false, error: new RecoveryError('scope'), fallback: { saved: true, storage: 'memory' } }
      if (!disposed) { recoveryOutcome.value = outcome; recoveryCurrent.value = false }
      return outcome
    }
    try {
      const outcome = await recovery.saveRecovery(state.key, { version: 1, baseRevision: state.baseRevision, snapshot: captured })
      if (outcome.saved) { wroteCopy = true; lastStored = captured.revision; if (!disposed) copiedAt.value = Date.now() }
      if (!disposed) { recoveryOutcome.value = outcome; recoveryCurrent.value = outcome.saved && session.snapshot().revision === captured.revision }
      return outcome
    } catch (reason) {
      const outcome: RecoveryOutcome = { operation: 'save', saved: false, error: reason, fallback: { saved: false, storage: null } }
      if (!disposed) { recoveryOutcome.value = outcome; recoveryCurrent.value = outcome.saved && session.snapshot().revision === captured.revision }
      return outcome
    }
  }
  /**
   * Nothing differs from the server: drop the copy this owner left, if any. Storage removes a copy only at the
   * given revision, so a copy another tab stored at a different revision stays, and nothing is written here.
   * A failed removal leaves the copy and reports nothing.
   */
  async function removeStored(target: RecoveryKey): Promise<RecoveryOutcome> {
    if (!wroteCopy) return recoveryOutcome.value
    const copy = await recovery.readRecovery(target).catch(() => undefined)
    // An edit during the read: its own flush stores the new text.
    if (!copy || dirty.value || pendingSave.value || copy.record?.pendingSave) return recoveryOutcome.value
    let revision: number | undefined
    if (copy.outcome.saved) {
      if (!copy.record) { wroteCopy = false; lastStored = undefined; copiedAt.value = null; return recoveryOutcome.value }
      // The copy's own revision, which a save can have written after this owner's last write. A copy newer
      // than this session's text belongs to another tab and stays.
      if (copy.record.snapshot.revision > session.snapshot().revision) return recoveryOutcome.value
      revision = copy.record.snapshot.revision
    } else {
      // The last write failed: the store's memory holds text that never reached storage. Storage still holds
      // the last copy this owner got into it.
      revision = lastStored
      if (revision === undefined) return recoveryOutcome.value
    }
    const outcome = await recovery.removeRecovery(target, revision)
      .catch((error: unknown): RecoveryOutcome => ({ operation: 'clear', saved: false, error, fallback: { saved: false, storage: null } }))
    // Not removed: a newer write of this owner replaced the copy meanwhile, and the next clean flush removes
    // that one; or another tab's copy holds a different revision, and it stays.
    if (outcome.saved && (outcome.removed || !copy.outcome.saved)) { wroteCopy = false; lastStored = undefined; copiedAt.value = null }
    if (outcome.saved && !disposed) recoveryOutcome.value = outcome
    return outcome
  }
  /**
   * A sign-out in another tab removed every copy in this browser (`purgeRecoveryStorage`). Text this owner has not
   * saved is written again at once; with nothing unsaved, nothing is written. After `stopRecovery` it stays removed.
   */
  const purges = typeof BroadcastChannel === 'undefined' ? undefined : new BroadcastChannel(RECOVERY_PURGE_CHANNEL)
  if (purges) purges.onmessage = () => {
    if (disposed || stopped) return
    wroteCopy = false; lastStored = undefined; copiedAt.value = null; recoveryCurrent.value = false
    recovery.storageCleared()
    void flushRecovery()
  }
  const unsubscribe = session.subscribe(change => {
    discarded.value = false; recoveredUntouched.value = false
    snapshot.value = { revision: change.revision, document: change.document }; recoveryCurrent.value = false
    if (writeTimer !== undefined) clearTimeout(writeTimer)
    if (!stopped) writeTimer = setTimeout(() => { void flushRecovery() }, 200)
  })
  function editMetadata(patch: Partial<PostEditableMetadata>, selection: RawSelection = { anchor: 0, head: 0, affinity: 'after' }) {
    if (disposed) return
    const current = session.snapshot()
    const changed = Object.entries(patch).some(([key, value]) => !same(current.document.metadata[key as keyof PostEditableMetadata], value))
    if (!changed) return
    const result = session.transact({ baseRevision: current.revision, origin: 'metadata', edits: [], envelope: { metadata: patch }, selection,
      historyGroup: `metadata:${Object.keys(patch).sort().join(',')}` })
    if (result.kind === 'rejected') failure.value = { code: 'field' }
  }
  function saveMode(kind: SaveKind, schedule: string | null): SaveMode {
    return { kind, editSession: options.editSession, ...(schedule === null ? {} : { expectedScheduleVersion: schedule }) }
  }
  async function execute(retry: boolean, creation?: SaveCreationContext, kind: SaveKind = 'explicit', schedule = knownSchedule): Promise<SaveResult | undefined> {
    if (disposed || stopped || busy.value) return
    if (conflict.value && !retry) { failure.value = { code: 'conflict' }; return }
    busy.value = true; failure.value = null; acknowledged = undefined
    try {
      const result = retry ? await (handler.state().pending ? handler.retry() : handler.resume())
        : await handler.save(crypto.randomUUID(), target.value.kind === 'draft' ? creation : undefined, saveMode(kind, schedule))
      if (disposed || stopped) return result
      if (result.recoveryOperations?.some(operation => operation.saved && operation.operation !== 'clear')) { wroteCopy = true; copiedAt.value = Date.now() }
      if (result.recovery) { recoveryOutcome.value = result.recovery; recoveryCurrent.value = result.recovery.saved }
      pendingSave.value = handler.state().pending
      syncRequest()
      if (result.kind === 'saved') {
        // The transport set it while the save ran, which the compiler does not follow.
        const answer = acknowledged as PostDocumentState | undefined
        snapshot.value = session.snapshot()
        // A save sent again gets its first answer, and somebody else can have saved since.
        if (answer && newest !== undefined && BigInt(answer.draftRevision) < BigInt(newest)) {
          conflict.value = true; failure.value = { code: 'conflict' }
          // The save has removed the browser copy, and this text is not the draft.
          await flushRecovery()
          return result
        }
        if (answer) { changes++; seen(answer.draftRevision); saved.value = answer; compareSchedule(answer) }
        // Text of the restored copy that this save did not hold is still only here.
        conflict.value = false; recovered.value = recoveredUntouched.value && dirty.value
        // The server holds this text now, so the browser copy the save wrote goes, even if the tab is closed next.
        if (!dirty.value && !pendingSave.value) await removeStored(handler.state().key)
      } else {
        if (result.code === 'conflict') conflict.value = true
        failure.value = result.code === 'signed_out' ? { code: 'signed_out' } : result.saved === 'unknown' ? { code: 'unconfirmed' }
          : result.code === 'conflict' || result.code === 'address_in_use' || result.code === 'unresolved' || result.code === 'recovery' ? { code: result.code }
          : result.error ? { code: 'server', detail: toErrorMessage(result.error) } : { code: 'transport' }
      }
      return result
    } finally { busy.value = false }
  }
  /** Caller must obtain an explicit choice to keep local changes before invoking this. */
  async function resolveConflict(latest: PostDocumentState): Promise<boolean> {
    if (disposed || stopped || busy.value || pendingSave.value || latest.postId !== saved.value?.postId || latest.location.space !== options.space) return false
    if (!await handler.rebaseRevision(latest.draftRevision)) return false
    const current = session.snapshot()
    if (!session.rebaseFrontmatter(current.document.frontmatter.raw, latest.document.frontmatter)) return false
    changes++; seen(latest.draftRevision); recoveredUntouched.value = false
    saved.value = latest; compareSchedule(latest); snapshot.value = session.snapshot(); conflict.value = false; failure.value = null
    await flushRecovery()
    return true
  }
  /** The page has read a draft that somebody else saved, and the author chooses between it and the text here. */
  function foundNewer(latest: PostDocumentState) { seen(latest.draftRevision); conflict.value = true; failure.value = { code: 'conflict' } }
  const storageState = computed<'tab_only' | 'not_saved' | 'saved_here' | null>(() => recoveryOutcome.value.error !== undefined
    ? recoveryOutcome.value.fallback.saved ? 'tab_only' : 'not_saved'
    : recoveryCurrent.value && dirty.value ? 'saved_here' : null)
  async function discardRecovery(expectedRevision: number): Promise<boolean> {
    if (disposed || stopped || busy.value || pendingSave.value || session.snapshot().revision !== expectedRevision) return false
    const state = handler.state(), result = await recovery.removeRecovery(state.key, expectedRevision)
    recoveryOutcome.value = result
    if (disposed || stopped) return false
    if (session.snapshot().revision !== expectedRevision || result.saved && result.removed !== true) {
      // A conditional deletion cannot approve losing edits made during its storage wait.
      await flushRecovery()
      return false
    }
    if (!result.saved) return false
    discarded.value = true; wroteCopy = false; lastStored = undefined
    if (writeTimer !== undefined) clearTimeout(writeTimer)
    return true
  }
  /**
   * For sign-out, which clears every browser copy: nothing of this owner writes one again. The store refuses
   * every write not yet started, including those of a save already in flight, and no new save starts.
   */
  function stopRecovery() {
    if (stopped || disposed) return
    stopped = true
    if (writeTimer !== undefined) clearTimeout(writeTimer)
    writeTimer = undefined
    handler.dispose(); recovery.setScope(null)
  }
  /** Takes back a discard when the author's text is kept after all: it is copied and saved automatically again. */
  function keepDiscarded() { discarded.value = false }
  async function dispose() {
    if (disposed) return
    await flushRecovery()
    disposed = true; unsubscribe(); purges?.close(); handler.dispose(); recovery.setScope(null); await recovery.close()
  }
  /**
   * Takes the publication fields of a fresh read of this post, such as after a publish. The draft and its
   * revision stay, so a save in flight or text typed since keeps its base.
   */
  function updateStatus(state: PostDocumentState) {
    const current = saved.value
    if (disposed || !current || state.postId !== current.postId) return
    seen(state.draftRevision)
    saved.value = { ...current, status: state.status, liveVersion: state.liveVersion, publishedRevision: state.publishedRevision, schedule: state.schedule, addressFollowsTitle: state.addressFollowsTitle }
    compareSchedule(state)
  }
  /** Takes the publication fields from `read`. A read that a save or action of this tab overtook can be the older state, so it is repeated. */
  async function readStatus(read: () => Promise<PostDocumentState>) {
    for (;;) {
      const before = changes, state = await read()
      if (before === changes || disposed) { updateStatus(state); return }
    }
  }
  /** Takes the schedule an action of this tab set or cancelled, which the writer therefore knows. */
  function setSchedule(schedule: PostSchedule) {
    if (disposed || !saved.value) return
    knownSchedule = schedule.version; changes++
    saved.value = { ...saved.value, schedule }; compareSchedule(saved.value)
  }
  /** Resolves once no save of this document is running. */
  function saveEnded() {
    if (!busy.value) return Promise.resolve()
    return new Promise<void>(resolve => { const stop = watch(busy, running => { if (!running) { stop(); resolve() } }, { flush: 'sync' }) })
  }
  /** Forgets the last failure once its cause is gone, such as an ended session after the same user signed in again. */
  function clearFailure() { failure.value = null }
  return { session, snapshot, saved, target, busy, dirty, recovered, recoveredUntouched: readonly(recoveredUntouched), discarded: readonly(discarded), conflict, failure, scheduleOutdated, pendingSave,
    recoveryOutcome, recoveryCurrent, storageState, copiedAt: readonly(copiedAt), editMetadata, flushRecovery, resolveConflict, foundNewer, discardRecovery, keepDiscarded, stopRecovery, clearFailure, updateStatus, readStatus, setSchedule, saveEnded, knownSchedule: () => knownSchedule, dispose,
    /** `schedule`: the version of the schedule an explicit save moves to its text, the one the writer has seen unless given. */
    save: (creation: SaveCreationContext, kind: SaveKind = 'explicit', schedule = knownSchedule) => execute(false, creation, kind, schedule), retry: () => execute(true) }
}