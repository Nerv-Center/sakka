/**
 * Managed article ownership, durable recovery and captured saves. Views never own persistence state.
 * The browser keeps a copy of the article only while it differs from the server or a save is pending.
 */
import { computed, readonly, ref, shallowRef } from 'vue'
import { saveDocumentFlight } from '../api/post-documents'
import { createSourceSession } from '../editor/visual/source-session'
import { createRecoveryStore, same, type RecoveryKey, type RecoveryOutcome, type RecoveryStore, type SourceTarget } from '../editor/visual/recovery'
import { createSaveFlightHandler, type PostDocumentState, type SaveCreationContext, type SaveFlight, type SaveKind, type SaveResult } from '../editor/visual/save-flight'
import type { DocumentDraft, PostEditableMetadata, RawSelection } from '../editor/visual/document-types'
import { toErrorMessage } from '../utils/error'

/** `editSession` names one edit session; every save of this owner carries it. */
export type VisualPostOptions = { userId: string; editSession: string; space: string; target: SourceTarget; initial?: PostDocumentState; document?: DocumentDraft;
  recovery?: RecoveryStore; transport?: (flight: SaveFlight) => Promise<PostDocumentState> }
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
  // A copy equal to the saved draft has nothing to restore. Its revision still starts the session, so later copies stay newer.
  const stale = !!restored.record && !restored.record.pendingSave && !!options.initial && same(restored.record.snapshot.document, options.initial.document)
  const left = stale ? await recovery.removeRecovery(key, restored.record!.snapshot.revision).catch(() => undefined) : undefined
  const reported = stale ? undefined : restored.record
  const initial = restored.record?.snapshot ?? { revision: 0, document: options.initial?.document ?? options.document ?? emptyArticle() }
  const session = createSourceSession(initial.document, initial.revision)
  const snapshot = shallowRef(session.snapshot()), saved = shallowRef(options.initial)
  const target = shallowRef<SourceTarget>({ ...options.target }), busy = ref(false), failure = shallowRef<OwnerFailure | null>(null)
  const recovered = ref(!!reported), conflict = ref(!!reported && !!options.initial && reported.baseRevision !== options.initial.draftRevision)
  /** A restored copy no one has edited yet: the page must not send it on its own. */
  const recoveredUntouched = ref(!!reported)
  const recoveryOutcome = shallowRef<RecoveryOutcome>(restored.outcome), pendingSave = shallowRef(restored.record?.pendingSave)
  const lastResult = shallowRef<SaveResult>(), recoveryCurrent = ref(restored.outcome.saved)
  const dirty = computed(() => saved.value ? !same(snapshot.value.document, saved.value.document) : snapshot.value.revision > 0)
  let disposed = false, discarded = false, writeTimer: ReturnType<typeof setTimeout> | undefined, acknowledged: PostDocumentState | undefined
  /** Revision of the newest copy this owner restored or wrote, which a clean state removes. */
  let stored = stale && left?.saved ? undefined : restored.record?.snapshot.revision
  const handler = createSaveFlightHandler({ session, recovery, key, requireCreationContext: true,
    baseRevision: restored.record?.baseRevision ?? options.initial?.draftRevision ?? null,
    transport: async flight => { const state = await (options.transport ?? (flight => saveDocumentFlight(options.space, flight)))(flight); acknowledged = state; return state } })
  function syncRequest() { if (!disposed) { const state = handler.state(); target.value = state.key.target; pendingSave.value = state.pending ?? pendingSave.value } }
  async function flushRecovery(): Promise<RecoveryOutcome> {
    if (writeTimer !== undefined) clearTimeout(writeTimer)
    writeTimer = undefined
    if (disposed || discarded) return recoveryOutcome.value
    const state = handler.state(), captured = session.snapshot()
    if (!dirty.value && !state.pending && !pendingSave.value) return removeStored(state.key)
    stored = Math.max(stored ?? 0, captured.revision)
    try {
      const outcome = await recovery.saveRecovery(state.key, { version: 1, baseRevision: state.baseRevision, snapshot: captured })
      if (!disposed) { recoveryOutcome.value = outcome; recoveryCurrent.value = outcome.saved && session.snapshot().revision === captured.revision }
      return outcome
    } catch (reason) {
      const outcome: RecoveryOutcome = { operation: 'save', saved: false, error: reason, fallback: { saved: false, storage: null } }
      if (!disposed) { recoveryOutcome.value = outcome; recoveryCurrent.value = outcome.saved && session.snapshot().revision === captured.revision }
      return outcome
    }
  }
  /** Nothing differs from the server: drop the copy this owner left, if any. A failed removal leaves the copy and reports nothing. */
  async function removeStored(target: RecoveryKey): Promise<RecoveryOutcome> {
    const revision = stored
    if (revision === undefined) return recoveryOutcome.value
    const outcome = await recovery.removeRecovery(target, revision)
      .catch((error: unknown): RecoveryOutcome => ({ operation: 'clear', saved: false, error, fallback: { saved: false, storage: null } }))
    if (outcome.saved) { if (stored === revision) stored = undefined; if (!disposed) recoveryOutcome.value = outcome }
    return outcome
  }
  const unsubscribe = session.subscribe(change => {
    discarded = false; recoveredUntouched.value = false
    snapshot.value = { revision: change.revision, document: change.document }; recoveryCurrent.value = false
    if (writeTimer !== undefined) clearTimeout(writeTimer)
    writeTimer = setTimeout(() => { void flushRecovery() }, 200)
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
  async function execute(retry: boolean, creation?: SaveCreationContext, kind: SaveKind = 'explicit'): Promise<SaveResult | undefined> {
    if (disposed || busy.value) return
    if (conflict.value && !retry) { failure.value = { code: 'conflict' }; return }
    busy.value = true; failure.value = null; acknowledged = undefined
    // The save writes the current text to the browser copy before it is sent.
    stored = Math.max(stored ?? 0, session.snapshot().revision)
    try {
      const result = retry ? await (handler.state().pending ? handler.retry() : handler.resume())
        : await handler.save(crypto.randomUUID(), target.value.kind === 'draft' ? creation : undefined, { kind, editSession: options.editSession })
      if (disposed) return result
      lastResult.value = result
      if (result.recovery) { recoveryOutcome.value = result.recovery; recoveryCurrent.value = result.recovery.saved }
      pendingSave.value = handler.state().pending
      syncRequest()
      if (result.kind === 'saved') {
        if (acknowledged) saved.value = acknowledged
        snapshot.value = session.snapshot()
        conflict.value = false; recovered.value = false
      } else {
        if (result.code === 'conflict') conflict.value = true
        failure.value = result.saved === 'unknown' ? { code: 'unconfirmed' }
          : result.code === 'conflict' || result.code === 'address_in_use' || result.code === 'signed_out' || result.code === 'unresolved' || result.code === 'recovery' ? { code: result.code }
          : result.error ? { code: 'server', detail: toErrorMessage(result.error) } : { code: 'transport' }
      }
      return result
    } finally { busy.value = false }
  }
  /** Caller must obtain an explicit choice to keep local changes before invoking this. */
  async function resolveConflict(latest: PostDocumentState): Promise<boolean> {
    if (disposed || busy.value || pendingSave.value || latest.postId !== saved.value?.postId || latest.location.space !== options.space) return false
    if (!await handler.rebaseRevision(latest.draftRevision)) return false
    const current = session.snapshot()
    if (!session.rebaseFrontmatter(current.document.frontmatter.raw, latest.document.frontmatter)) return false
    saved.value = latest; snapshot.value = session.snapshot(); conflict.value = false; failure.value = null
    await flushRecovery()
    return true
  }
  const storageState = computed<'tab_only' | 'not_saved' | 'saved_here' | null>(() => recoveryOutcome.value.error !== undefined
    ? recoveryOutcome.value.fallback.saved ? 'tab_only' : 'not_saved'
    : recoveryCurrent.value && dirty.value ? 'saved_here' : null)
  async function discardRecovery(expectedRevision: number): Promise<boolean> {
    if (disposed || busy.value || pendingSave.value || session.snapshot().revision !== expectedRevision) return false
    const state = handler.state(), result = await recovery.removeRecovery(state.key, expectedRevision)
    recoveryOutcome.value = result
    if (disposed) return false
    if (session.snapshot().revision !== expectedRevision || result.saved && result.removed !== true) {
      // A conditional deletion cannot approve losing edits made during its storage wait.
      await flushRecovery()
      return false
    }
    if (!result.saved) return false
    discarded = true; stored = undefined
    if (writeTimer !== undefined) clearTimeout(writeTimer)
    return true
  }
  async function dispose() {
    if (disposed) return
    await flushRecovery()
    disposed = true; unsubscribe(); handler.dispose(); recovery.setScope(null); await recovery.close()
  }
  /** Forgets the last failure once its cause is gone, such as an ended session after the same user signed in again. */
  function clearFailure() { failure.value = null }
  return { session, snapshot, saved, target, busy, dirty, recovered, recoveredUntouched: readonly(recoveredUntouched), conflict, failure, lastResult, pendingSave,
    recoveryOutcome, recoveryCurrent, storageState, editMetadata, flushRecovery, resolveConflict, discardRecovery, clearFailure, dispose,
    save: (creation: SaveCreationContext, kind: SaveKind = 'explicit') => execute(false, creation, kind), retry: () => execute(true) }
}