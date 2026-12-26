import type { DocumentDraft, SavedRevision, SourceSession, SourceSnapshot } from './document-types'
import type { PostStatus } from '../../api/generated/post_status.tb'
import { RecoveryError, validSavedRevision, validUuid, validateRecoveryRecord, validateSaveFlight,
  type RecoveryKey, type RecoveryOutcome, type RecoveryRecord, type RecoveryStore, type SourceTarget } from './recovery'

export type { SourceTarget } from './recovery'
/** Without a slug the server derives one from the title and returns it in the location. */
export type SaveCreationContext = { category: string; slug?: string; file?: { sourceHash: string } }
/** Whether a save was started by the timer or by the writer, and the edit session it belongs to. */
export type SaveKind = 'automatic' | 'explicit'
/** `expectedScheduleVersion`: the schedule of the post this tab knows. An explicit save moves only that one to the new text. */
export type SaveMode = { kind: SaveKind; editSession: string; expectedScheduleVersion?: SavedRevision }
export type SaveFlight = { creation?: SaveCreationContext; mode?: SaveMode; requestId: string; target: SourceTarget; requested: SourceSnapshot; expectedRevision: SavedRevision | null }
export type PostLocation = { space: string; category: string; slug: string }
export type PostSchedule = { version: SavedRevision; savedRevision: SavedRevision; dueAt: string
  state: 'waiting' | 'admitted' | 'blocked' | 'cancelled'; operationId: string | null }
export type PostDocumentState = { postId: string; location: PostLocation; draftRevision: SavedRevision
  publishedRevision: SavedRevision | null; document: DocumentDraft; schedule: PostSchedule | null
  status: PostStatus; liveVersion: number | null; addressFollowsTitle: boolean }
/** Whether the post waits for a time that publishes it without its latest text. */
export const scheduleLacksDraft = (state: PostDocumentState) => state.schedule?.state === 'waiting' && state.schedule.savedRevision !== state.draftRevision
export type SaveAck = { serverRevision: SavedRevision; localRevision: number; dirty: boolean }
type FailureCode = 'busy' | 'unresolved' | 'no_flight' | 'invalid_request' | 'transport' | 'rejected' | 'conflict' | 'address_in_use' | 'signed_out' | 'invalid_response' | 'ack_conflict' | 'scope' | 'replay' | 'recovery'
export type SaveResult =
  | { kind: 'saved'; saved: true; ack: SaveAck; key: RecoveryKey; recovery: RecoveryOutcome; recoveryOperations: RecoveryOutcome[] }
  | { kind: 'failed'; saved: boolean | 'unknown'; code: FailureCode; error?: unknown; recovery?: RecoveryOutcome; recoveryOperations?: RecoveryOutcome[] }
export interface SaveFlightOptions {
  requireCreationContext?: boolean
  session: SourceSession; recovery: RecoveryStore; key: RecoveryKey; baseRevision: SavedRevision | null
  /** The future typed API adapter owns HTTP/auth/CSRF; retries receive the identical frozen request. */
  transport(flight: SaveFlight): Promise<PostDocumentState>
}

/** One outstanding request per owner. An unknown outcome blocks new IDs until explicitly retried. */
export function createSaveFlightHandler(options: SaveFlightOptions) {
  const { session, recovery: recoveryStore, transport } = options
  let key = structuredClone(options.key), baseRevision = options.baseRevision
  recoveryStore.scopeToken(key)
  if ((baseRevision !== null && !validSavedRevision(baseRevision)) || (key.target.kind === 'draft') !== (baseRevision === null)) throw new RecoveryError('invalid_record')
  let pending: SaveFlight | undefined, token: number | undefined, busy = false, disposed = false
  /** Whether `pending` has gone out before, so the server may have stored it. */
  let attempted = false
  function assertScope(expected = token): void {
    if (disposed) throw new RecoveryError('scope')
    recoveryStore.scopeToken(key, expected)
  }
  let operations: RecoveryOutcome[] = []
  const operationSnapshot = () => operations.map(value => ({ ...value, fallback: { ...value.fallback } }))
  const track = (value: RecoveryOutcome): RecoveryOutcome => { operations.push({ ...value, fallback: { ...value.fallback } }); return value }
  const failed = (code: FailureCode, saved: boolean | 'unknown', error?: unknown, recovery?: RecoveryOutcome): SaveResult =>
    ({ kind: 'failed', code, saved, recoveryOperations: ['busy', 'unresolved', 'no_flight', 'invalid_request', 'scope', 'replay'].includes(code) ? [] : operationSnapshot(),
      ...(error === undefined ? {} : { error }), ...(recovery === undefined ? {} : { recovery }) })
  function currentRecord(): RecoveryRecord { return { version: 1, baseRevision, snapshot: session.snapshot() } }
  async function retain(): Promise<RecoveryOutcome> {
    try { return track(await recoveryStore.saveRecovery(key, currentRecord())) }
    catch (error) { return track({ operation: 'save', saved: false, error, fallback: { saved: false, storage: null } }) }
  }
  async function acknowledgeSave(flight: SaveFlight, result: PostDocumentState): Promise<SaveResult> {
    if (!pending || !same(pending, flight)) return failed('replay', 'unknown')
    try { assertScope() }
    catch (error) { return failed('scope', 'unknown', error) }
    if (!matches(flight, result, key.space)) return failed('invalid_response', 'unknown', undefined, await retain())
    const ownerToken = token
    const before = session.snapshot()
    const alreadyRebased = same(before.document.frontmatter, result.document.frontmatter)
    if ((baseRevision !== flight.expectedRevision && baseRevision !== result.draftRevision)
      || (!alreadyRebased && (before.document.frontmatter.bodySeparator !== flight.requested.document.frontmatter.bodySeparator
        || !session.rebaseFrontmatter(flight.requested.document.frontmatter.raw, result.document.frontmatter)))) {
      return failed('ack_conflict', true, undefined, await retain())
    }
    const adoptedKey: RecoveryKey = key.target.kind === 'draft' ? { ...key, target: { kind: 'post', postId: result.postId } } : key
    const snapshot = session.snapshot()
    const ack: SaveAck = { serverRevision: result.draftRevision, localRevision: flight.requested.revision,
      dirty: snapshot.revision !== flight.requested.revision }
    let recovery: RecoveryOutcome
    try { recovery = await recoveryStore.acknowledgeRecovery(key, flight, { version: 1, baseRevision: result.draftRevision, snapshot }, adoptedKey) }
    catch (error) { recovery = { operation: 'ack', saved: false, error, fallback: { saved: false, storage: null } } }
    try { assertScope(ownerToken) }
    catch (error) { return failed('scope', true, error) }
    track(recovery)
    // A failed local ACK leaves the original durable request available for the
    // same idempotent retry, even though the server has confirmed saving it.
    if (!recovery.saved) return { kind: 'saved', saved: true, ack: { ...ack, dirty: session.snapshot().revision !== flight.requested.revision },
      key: structuredClone(key), recovery, recoveryOperations: operationSnapshot() }
    key = adoptedKey; baseRevision = result.draftRevision
    pending = undefined; token = undefined
    if (!ack.dirty) {
      const cleared = await recoveryStore.removeRecovery(key, flight.requested.revision).catch(error =>
        ({ operation: 'clear', saved: false, error, fallback: { saved: false, storage: null } }) as RecoveryOutcome)
      track(cleared)
      // Keep a preceding storage failure visible even if conditional cleanup succeeds.
      if (recovery.error === undefined) recovery = cleared
      else recovery = { ...recovery, fallback: { ...cleared.fallback } }
    }
    // Storage can yield to typing after the server reply. Keep that later source
    // recoverable and compute dirty at delivery, not at the start of cleanup.
    if (session.snapshot().revision !== snapshot.revision) recovery = await retain()
    try { assertScope(ownerToken) }
    catch (error) { return failed('scope', true, error) }
    ack.dirty = session.snapshot().revision !== flight.requested.revision
    return { kind: 'saved', saved: true, ack, key: structuredClone(key), recovery, recoveryOperations: operationSnapshot() }
  }
  async function execute(): Promise<SaveResult> {
    if (busy) return failed('busy', false)
    if (!pending) return failed('no_flight', false)
    busy = true
    operations = []
    const flight = structuredClone(pending)
    let sent = false
    try {
      assertScope()
      if (options.requireCreationContext && flight.target.kind === 'draft' && !flight.creation) return failed('invalid_request', false)
      const persisted = track(await recoveryStore.beginSave(key, flight, currentRecord()))
      if (!persisted.saved) return failed('recovery', false, persisted.error, persisted)
      assertScope()
      sent = true
      const result = await transport(structuredClone(flight))
      return await acknowledgeSave(flight, result)
    } catch (error) {
      try { assertScope() }
      catch (scopeError) { return failed('scope', sent ? 'unknown' : false, scopeError) }
      if (error instanceof RecoveryError && error.code === 'scope') return failed('scope', sent ? 'unknown' : false, error)
      if (!sent && error instanceof RecoveryError) return failed('invalid_request', false, error)
      const status = error && typeof error === 'object' && 'status' in error ? error.status : undefined
      const code = error && typeof error === 'object' && 'code' in error ? error.code : undefined
      // A used address is answered before any write and is fixed by choosing another
      // slug, so it releases the request without marking a revision conflict.
      const addressInUse = code === 'address_in_use'
      const conflict = !addressInUse && (status === 409 || code === 'conflict')
      // The server checks the session before any write, so a 401 saved nothing. An earlier attempt may have, so that request is kept.
      const signedOut = status === 401
      if (signedOut && attempted) return failed('signed_out', 'unknown', error, await retain())
      if (conflict || addressInUse || signedOut || (typeof status === 'number' && [400, 403, 404, 413, 422].includes(status))) {
        let retained: RecoveryOutcome
        try { retained = track(await recoveryStore.rejectSave(key, flight, currentRecord())) }
        catch (recoveryError) { retained = track({ operation: 'save', saved: false, error: recoveryError, fallback: { saved: false, storage: null } }) }
        try { assertScope() } catch (scopeError) { return failed('scope', false, scopeError) }
        if (retained.saved) { pending = undefined; token = undefined }
        return failed(conflict ? 'conflict' : addressInUse ? 'address_in_use' : signedOut ? 'signed_out' : 'rejected', false, error, retained)
      }
      return failed('transport', 'unknown', error, await retain())
    } finally { busy = false; attempted = attempted || sent }
  }
  return {
    state() { assertScope(); return { key: structuredClone(key), baseRevision, busy, pending: pending ? structuredClone(pending) : undefined } },
    dispose() { disposed = true },
    async save(requestId: string, creation?: SaveCreationContext, mode?: SaveMode): Promise<SaveResult> {
      if (busy) return failed('busy', false)
      if (pending) return failed('unresolved', 'unknown')
      if (!validUuid(requestId)) return failed('invalid_request', false)
      busy = true
      try {
        if (disposed) throw new RecoveryError('scope')
        token = recoveryStore.scopeToken(key)
        // Before any wait: `mode` was chosen for this text.
        const requested = session.snapshot()
        const stored = await recoveryStore.readRecovery(key)
        assertScope()
        if (stored.record?.pendingSave) return failed('unresolved', 'unknown')
        validateRecoveryRecord({ version: 1, baseRevision, snapshot: requested })
        const flight: SaveFlight = { requestId, target: structuredClone(key.target), requested, expectedRevision: baseRevision,
          ...(creation === undefined ? {} : { creation: structuredClone(creation) }),
          ...(mode === undefined ? {} : { mode: { ...mode } }) }
        validateSaveFlight(flight)
        if (options.requireCreationContext && key.target.kind === 'draft' && !creation) return failed('invalid_request', false)
        pending = flight; attempted = false
      } catch (error) { return failed(error instanceof RecoveryError && error.code === 'scope' ? 'scope' : 'invalid_request', false, error) }
      finally { busy = false }
      return execute()
    },
    async resume(): Promise<SaveResult> {
      if (busy) return failed('busy', false)
      busy = true
      try {
        if (disposed) throw new RecoveryError('scope')
        token = recoveryStore.scopeToken(key)
        const record = (await recoveryStore.readRecovery(key)).record
        assertScope()
        if (!record?.pendingSave) return failed('no_flight', false)
        validateSaveFlight(record.pendingSave)
        const current = session.snapshot()
        if (!same(record.pendingSave.target, key.target) || baseRevision !== record.baseRevision
          || current.revision < record.snapshot.revision
          || (current.revision === record.snapshot.revision && !same(current, record.snapshot))) return failed('invalid_request', false)
        pending = structuredClone(record.pendingSave); attempted = true
      } catch (error) { return failed(error instanceof RecoveryError && error.code === 'scope' ? 'scope' : 'invalid_request', false, error) }
      finally { busy = false }
      return execute()
    },
    async rebaseRevision(revision: SavedRevision): Promise<boolean> {
      assertScope()
      if (busy || pending || key.target.kind !== 'post' || !validSavedRevision(revision)
        || (baseRevision !== null && BigInt(revision) < BigInt(baseRevision))) return false
      busy = true
      try {
        const owner = recoveryStore.scopeToken(key), stored = await recoveryStore.readRecovery(key)
        assertScope(owner)
        if (stored.record?.pendingSave) return false
        baseRevision = revision
        return true
      } finally { busy = false }
    },
    retry: execute,
    acknowledgeSave,
  }
}
function matches(flight: SaveFlight, result: PostDocumentState, space: string): boolean {
  if (!result || !validUuid(result.postId) || !result.location || result.location.space !== space
    || typeof result.location.category !== 'string' || typeof result.location.slug !== 'string'
    || (flight.creation !== undefined && (result.location.category !== flight.creation.category
      || (flight.creation.slug === undefined ? !result.location.slug : result.location.slug !== flight.creation.slug)))
    || !validSavedRevision(result.draftRevision)
    || (flight.expectedRevision !== null && BigInt(result.draftRevision) < BigInt(flight.expectedRevision))
    || (flight.target.kind === 'post' && flight.target.postId !== result.postId)) return false
  try { validateRecoveryRecord({ version: 1, baseRevision: result.draftRevision, snapshot: { revision: flight.requested.revision, document: result.document } }) }
  catch { return false }
  // Saving may patch the raw persistence header. Silent semantic server changes
  // are a mismatched response; they must never overwrite later local edits/history.
  return result.document.body === flight.requested.document.body
    && same(result.document.metadata, flight.requested.document.metadata)
    && same(result.document.tableSources, flight.requested.document.tableSources)
}
function same(a: unknown, b: unknown): boolean {
  if (a === b) return true
  if (!a || !b || typeof a !== 'object' || typeof b !== 'object' || Array.isArray(a) !== Array.isArray(b)) return false
  const left = Object.keys(a), right = Object.keys(b)
  return left.length === right.length && left.every(key => Object.hasOwn(b, key)
    && same((a as Record<string, unknown>)[key], (b as Record<string, unknown>)[key]))
}
