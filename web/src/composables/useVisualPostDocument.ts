/** Managed article ownership, durable recovery and captured saves. Views never own persistence state. */
import { computed, ref, shallowRef } from 'vue'
import { saveDocumentFlight } from '../api/post-documents'
import { createSourceSession } from '../editor/visual/source-session'
import { createRecoveryStore, same, type RecoveryOutcome, type RecoveryStore, type SourceTarget } from '../editor/visual/recovery'
import { createSaveFlightHandler, type PostDocumentState, type SaveCreationContext, type SaveFlight, type SaveResult } from '../editor/visual/save-flight'
import type { DocumentDraft, PostEditableMetadata, RawSelection } from '../editor/visual/document-types'
import { toErrorMessage } from '../utils/error'

export type VisualPostOptions = { userId: string; space: string; target: SourceTarget; initial?: PostDocumentState; document?: DocumentDraft;
  recovery?: RecoveryStore; transport?: (flight: SaveFlight) => Promise<PostDocumentState> }
export type VisualPostDocument = Awaited<ReturnType<typeof useVisualPostDocument>>
export function emptyArticle(byline = '', visibility = 'public'): DocumentDraft {
  return { frontmatter: { raw: '', bodySeparator: '' }, body: '', tableSources: [],
    metadata: { title: '', summary: '', byline, tags: [], draft: true, date: new Date().toISOString().slice(0, 10), publishAt: null,
      visibility, sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null } }
}
export async function useVisualPostDocument(options: VisualPostOptions) {
  const recovery = options.recovery ?? createRecoveryStore()
  const key = { userId: options.userId, space: options.space, target: options.target }
  recovery.setScope(key)
  if (options.initial && (options.initial.location.space !== options.space || options.target.kind !== 'post' || options.initial.postId !== options.target.postId)) throw new Error('Article scope changed. Reopen the article.')
  const restored = await recovery.readRecovery(key)
  const initial = restored.record?.snapshot ?? { revision: 0, document: options.initial?.document ?? options.document ?? emptyArticle() }
  const session = createSourceSession(initial.document, initial.revision)
  const snapshot = shallowRef(session.snapshot()), saved = shallowRef(options.initial)
  const target = shallowRef<SourceTarget>({ ...options.target }), busy = ref(false), error = ref('')
  const recovered = ref(!!restored.record), conflict = ref(!!restored.record && !!options.initial && restored.record.baseRevision !== options.initial.draftRevision)
  const recoveryOutcome = shallowRef<RecoveryOutcome>(restored.outcome), pendingSave = shallowRef(restored.record?.pendingSave)
  const lastResult = shallowRef<SaveResult>(), recoveryCurrent = ref(restored.outcome.saved)
  const dirty = computed(() => saved.value ? !same(snapshot.value.document, saved.value.document) : snapshot.value.revision > 0)
  let disposed = false, discarded = false, writeTimer: ReturnType<typeof setTimeout> | undefined, acknowledged: PostDocumentState | undefined
  const handler = createSaveFlightHandler({ session, recovery, key, requireCreationContext: true,
    baseRevision: restored.record?.baseRevision ?? options.initial?.draftRevision ?? null,
    transport: async flight => { const state = await (options.transport ?? (flight => saveDocumentFlight(options.space, flight)))(flight); acknowledged = state; return state } })
  function syncRequest() { if (!disposed) { const state = handler.state(); target.value = state.key.target; pendingSave.value = state.pending ?? pendingSave.value } }
  async function flushRecovery(): Promise<RecoveryOutcome> {
    if (writeTimer !== undefined) clearTimeout(writeTimer)
    writeTimer = undefined
    if (disposed || discarded) return recoveryOutcome.value
    const state = handler.state(), captured = session.snapshot()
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
  const unsubscribe = session.subscribe(change => {
    discarded = false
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
    if (result.kind === 'rejected') error.value = 'The article field could not be changed.'
  }
  async function execute(retry: boolean, creation?: SaveCreationContext): Promise<SaveResult | undefined> {
    if (disposed || busy.value) return
    if (conflict.value && !retry) { error.value = 'A newer saved version exists. Review it before saving.'; return }
    busy.value = true; error.value = ''; acknowledged = undefined
    try {
      const result = retry ? await (handler.state().pending ? handler.retry() : handler.resume())
        : await handler.save(crypto.randomUUID(), target.value.kind === 'draft' ? creation : undefined)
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
        error.value = result.saved === 'unknown' ? 'Save not confirmed. Retry the pending save.'
          : result.code === 'conflict' ? 'A newer saved version exists. Review it before saving.'
          : result.code === 'address_in_use' ? 'This address is already in use. Change the slug in Settings.'
          : result.code === 'signed_out' ? 'You are signed out. Sign in again to save.'
          : result.code === 'unresolved' ? 'Retry the pending save before saving again.'
          : result.code === 'recovery' ? 'The save could not be retained on this device. Try again.'
          : result.error ? toErrorMessage(result.error) : 'The article could not be saved. Try again.'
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
    saved.value = latest; snapshot.value = session.snapshot(); conflict.value = false; error.value = ''
    await flushRecovery()
    return true
  }
  const storageMessage = computed(() => recoveryOutcome.value.error !== undefined
    ? recoveryOutcome.value.fallback.saved ? 'Recovery is available only in this tab.' : 'Recovery could not be saved.'
    : recoveryCurrent.value && dirty.value ? 'Saved on this device' : '')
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
    discarded = true
    if (writeTimer !== undefined) clearTimeout(writeTimer)
    return true
  }
  async function dispose() {
    if (disposed) return
    await flushRecovery()
    disposed = true; unsubscribe(); handler.dispose(); recovery.setScope(null); await recovery.close()
  }
  return { session, snapshot, saved, target, busy, dirty, recovered, conflict, error, lastResult, pendingSave,
    recoveryOutcome, recoveryCurrent, storageMessage, editMetadata, flushRecovery, resolveConflict, discardRecovery, dispose,
    save: (creation: SaveCreationContext) => execute(false, creation), retry: () => execute(true) }
}