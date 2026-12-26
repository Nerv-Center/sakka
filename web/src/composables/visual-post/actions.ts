/** Publish, unpublish and schedule the exact saved head selected by the action; later typing stays private. */
import { ref, shallowRef } from 'vue'
import { cancelPostSchedule, deletePostDocument, getPostDocument, getPostPublication, publishPostDocument, schedulePostDocument, unpublishPostDocument, type PublicationOperation } from '../../api/post-documents'
import type { VisualPostDocument } from '../useVisualPostDocument'
import type { PostDocumentState, SaveCreationContext } from '../../editor/visual/save-flight'
import { toErrorMessage } from '../../utils/error'
import { HttpError, SignedOutError } from '../../api/http-error'
import type { Gate } from './session-gate'
/** What a publish, unpublish, delete or schedule request has reached; the page turns it into text. */
export type ActionNotice = { action: 'publish' | 'unpublish' | 'delete'; state: 'queued' | 'building' | 'succeeded' | 'failed' | 'interrupted' | 'status_unavailable' | 'status_retrying' }
  | { action: 'schedule'; state: 'scheduled'; dueAt: string } | { action: 'schedule'; state: 'cancelled' }
/**
 * Why a request did not go out or was not confirmed. `detail` carries the server's own message.
 * `live_changed`: the published post changed since the live version the request named, so nothing changed.
 * `retry`: nothing was queued and no request is waiting, and the same action can work in a moment.
 */
export type ActionFailure = { code: 'pending_save' | 'conflict' | 'not_saved' | 'request_pending' | 'choose_time' | 'delete_blocked' | 'delete_unconfirmed' | 'unpublish_unconfirmed' | 'saved_server' | 'live_changed' | 'server'; detail?: string; retry?: true }
/** A version note, and the live version the author saw, which the server checks is still live. */
export type PublishOptions = { note?: string; expectedLiveVersion?: number }
type PendingAction = { kind: 'publish'; postId: string; revision: string; requestId: string; options: PublishOptions }
  | { kind: 'delete'; postId: string; revision: string; requestId: string }
  | { kind: 'unpublish'; postId: string; requestId: string; expectedLiveVersion: number }
  | { kind: 'schedule'; postId: string; revision: string; requestId: string; dueAt: string; scheduleVersion: string | null }
type Publication = Exclude<PendingAction, { kind: 'schedule' }>
/**
 * `onSucceeded` runs when a publication, an unpublish or a schedule has changed the post, so the host can reload its status.
 * `onReplaced` gets a draft that is newer than the one saved here, found before a publish or schedule, which was then not sent.
 * The rename of a file writes such a draft while the post is open.
 */
export type ActionHooks = { onSucceeded?(postId: string): Promise<void>; onReplaced?(latest: PostDocumentState): Promise<void> }
/** Every request passes `transport.gate`. */
export function createDocumentActions(owner: VisualPostDocument, location: () => SaveCreationContext,
  transport: { publish?: typeof publishPostDocument; unpublish?: typeof unpublishPostDocument; schedule?: typeof schedulePostDocument; cancel?: typeof cancelPostSchedule; status?: typeof getPostPublication; remove?: typeof deletePostDocument; document?: typeof getPostDocument; gate: Gate },
  hooks: ActionHooks = {}) {
  const gate = transport.gate
  const busy = ref(false), failure = shallowRef<ActionFailure | null>(null), notice = shallowRef<ActionNotice | null>(null), operation = shallowRef<PublicationOperation>(), pending = shallowRef<PendingAction>()
  const removing = ref(false), removed = ref(false)
  /** The draft revision of the last publish or schedule that the server accepted; a new object for each. */
  const taken = shallowRef<{ revision: string }>()
  let disposed = false, statusEpoch = 0, statusTimer: ReturnType<typeof setTimeout> | undefined
  /** The status check that stopped because the author is signed out; `resumeStatus` runs it again. */
  let pausedStatus: (() => Promise<void>) | undefined
  function stopStatus() { statusEpoch++; pausedStatus = undefined; if (statusTimer !== undefined) clearTimeout(statusTimer); statusTimer = undefined }
  function publicationResult(flight: Publication, result: PublicationOperation) {
    operation.value = result
    const deletion = flight.kind === 'delete', waiting = result.status === 'queued' || result.status === 'building'
    if (deletion) removing.value = waiting
    if (result.status === 'succeeded') {
      notice.value = { action: flight.kind, state: 'succeeded' }
      if (deletion) removed.value = true
      else {
        if (flight.kind === 'publish' && owner.saved.value?.postId === flight.postId) owner.saved.value = { ...owner.saved.value, publishedRevision: flight.revision }
        void refreshStatus(flight.postId)
      }
    } else if (result.status === 'failed' || result.status === 'interrupted') {
      notice.value = { action: flight.kind, state: result.status }
    } else notice.value = { action: flight.kind, state: result.status === 'building' ? 'building' : 'queued' }
    return waiting
  }
  /** A failed reload leaves the old status on screen, so the author is told why. */
  async function refreshStatus(postId: string) {
    try { await hooks.onSucceeded?.(postId) }
    catch (reason) { if (!disposed) failure.value = { code: 'server', detail: toErrorMessage(reason) } }
  }
  function trackPublication(flight: Publication, result: PublicationOperation) {
    stopStatus()
    const epoch = statusEpoch
    if (!publicationResult(flight, result)) return
    async function poll() {
      try {
        const latest = await gate(() => (transport.status ?? getPostPublication)(flight.postId, result.id))
        if (disposed || statusEpoch !== epoch) return
        if (!publicationResult(flight, latest)) return
      } catch (reason) {
        if (disposed || statusEpoch !== epoch) return
        // Signed out: nothing was sent and the status is not unknown, so the check waits for `resumeStatus`.
        if (reason instanceof SignedOutError) { pausedStatus = poll; return }
        const status = reason && typeof reason === 'object' && 'status' in reason ? reason.status : undefined
        if (status === 403 || status === 404) { notice.value = { action: flight.kind, state: 'status_unavailable' }; return }
        notice.value = { action: flight.kind, state: 'status_retrying' }
      }
      statusTimer = setTimeout(() => { void poll() }, 2000)
    }
    statusTimer = setTimeout(() => { void poll() }, 2000)
  }
  /** Whether `revision` is still the server's draft. Gives a newer draft to `onReplaced`; a failed read is reported. */
  async function stillCurrent(postId: string, revision: string): Promise<boolean> {
    let latest: PostDocumentState
    try { latest = await gate(() => (transport.document ?? getPostDocument)(postId)) }
    catch (reason) {
      if (!disposed) failure.value = { code: 'server', detail: toErrorMessage(reason), retry: true }
      return false
    }
    await owner.saveEnded()
    if (disposed) return false
    // A save from here during the read was accepted, so the server's draft was `revision` until then.
    if (latest.draftRevision === revision || owner.saved.value?.draftRevision !== revision) return true
    await hooks.onReplaced?.(latest)
    return false
  }
  async function capture(): Promise<{ postId: string; revision: string } | undefined> {
    if (owner.pendingSave.value) { failure.value = { code: 'pending_save' }; return }
    if (owner.conflict.value) { failure.value = { code: 'conflict' }; return }
    if (!owner.saved.value || owner.dirty.value) {
      const result = await owner.save(location())
      if (!result || result.kind !== 'saved' || !owner.saved.value || owner.pendingSave.value) { failure.value = { code: 'not_saved' }; return }
      return { postId: owner.saved.value.postId, revision: result.ack.serverRevision }
    }
    const { postId, draftRevision: revision } = owner.saved.value
    return await stillCurrent(postId, revision) ? { postId, revision } : undefined
  }
  async function send() {
    const flight = pending.value
    if (!flight || disposed) return
    try {
      if (flight.kind !== 'schedule') {
        const result = await gate(() => flight.kind === 'delete' ? (transport.remove ?? deletePostDocument)(flight.postId, flight.revision, flight.requestId)
          : flight.kind === 'unpublish' ? (transport.unpublish ?? unpublishPostDocument)(flight.postId, flight.requestId, flight.expectedLiveVersion)
          : (transport.publish ?? publishPostDocument)(flight.postId, flight.revision, flight.requestId, flight.options))
        if (disposed) return
        if (flight.kind === 'publish') taken.value = { revision: flight.revision }
        trackPublication(flight, result)
      } else {
        const result = await gate(() => (transport.schedule ?? schedulePostDocument)(flight.postId, flight.revision, flight.scheduleVersion, flight.dueAt, flight.requestId))
        if (disposed) return
        taken.value = { revision: flight.revision }
        if (owner.saved.value?.postId === flight.postId) owner.setSchedule(result)
        notice.value = { action: 'schedule', state: 'scheduled', dueAt: result.dueAt }
        void refreshStatus(flight.postId)
      }
      pending.value = undefined
    } catch (reason) {
      if (disposed) return
      const status = reason && typeof reason === 'object' && 'status' in reason ? reason.status : undefined
      if (typeof status === 'number' && [400, 403, 404, 409, 413, 422].includes(status)) { pending.value = undefined; if (flight.kind === 'delete') removing.value = false }
      const refusal = reason instanceof HttpError && reason.status === 409 ? reason.code : undefined
      if (flight.kind === 'schedule' && status === 409) void refreshStatus(flight.postId)
      failure.value = refusal === 'live_changed' ? { code: 'live_changed' }
        : refusal === 'file_being_renamed' ? { code: owner.dirty.value ? 'server' : 'saved_server', detail: toErrorMessage(reason), retry: true }
        : { code: flight.kind === 'delete' ? 'delete_unconfirmed' : flight.kind === 'unpublish' ? 'unpublish_unconfirmed' : 'saved_server', detail: toErrorMessage(reason) }
    }
  }
  /**
   * `replaced`: the version of the schedule the author has seen, which a new time replaces. The server refuses when another one
   * waits by then, which the save in `capture` can bring.
   */
  async function begin(kind: 'publish' | 'schedule', dueAt?: string, options: PublishOptions = {}, replaced = owner.saved.value?.schedule?.version ?? null) {
    if (busy.value || disposed || removing.value || removed.value) return
    if (pending.value) { failure.value = { code: 'request_pending' }; return }
    busy.value = true; failure.value = null; notice.value = null
    try {
      const captured = await capture()
      if (!captured || disposed) return
      const requestId = crypto.randomUUID()
      if (kind === 'schedule') {
        if (!dueAt || !Number.isFinite(Date.parse(dueAt))) { failure.value = { code: 'choose_time' }; return }
        pending.value = { ...captured, requestId, kind, dueAt: new Date(dueAt).toISOString(), scheduleVersion: replaced }
      } else pending.value = { ...captured, requestId, kind, options }
      await send()
    } finally { busy.value = false }
  }
  async function retry() { if (busy.value || disposed) return; busy.value = true; failure.value = null; try { await send() } finally { busy.value = false } }
  async function remove() {
    const saved = owner.saved.value
    if (!saved || disposed || busy.value || removing.value || removed.value) return
    if (pending.value || owner.pendingSave.value || owner.busy.value) { failure.value = { code: 'delete_blocked' }; return }
    busy.value = true; removing.value = true; failure.value = null; notice.value = null
    pending.value = { kind: 'delete', postId: saved.postId, revision: saved.draftRevision, requestId: crypto.randomUUID() }
    try { await send() } finally { busy.value = false }
  }
  /** Takes the live post down; the draft stays. `expectedLiveVersion` is the live version the author saw. */
  async function unpublish(expectedLiveVersion: number) {
    const saved = owner.saved.value
    if (!saved || disposed || busy.value || removing.value || removed.value) return
    if (pending.value) { failure.value = { code: 'request_pending' }; return }
    busy.value = true; failure.value = null; notice.value = null
    pending.value = { kind: 'unpublish', postId: saved.postId, requestId: crypto.randomUUID(), expectedLiveVersion }
    try { await send() } finally { busy.value = false }
  }
  async function cancelSchedule() {
    const saved = owner.saved.value
    if (!saved?.schedule || busy.value || disposed || removing.value || removed.value) return
    busy.value = true; failure.value = null
    try {
      const version = saved.schedule.version
      const schedule = await gate(() => (transport.cancel ?? cancelPostSchedule)(saved.postId, version))
      if (!disposed && owner.saved.value?.postId === saved.postId) { owner.setSchedule(schedule); notice.value = { action: 'schedule', state: 'cancelled' }; void refreshStatus(saved.postId) }
    } catch (reason) {
      if (disposed) return
      if (reason instanceof HttpError && reason.status === 409) void refreshStatus(saved.postId)
      failure.value = { code: 'server', detail: toErrorMessage(reason) }
    } finally { busy.value = false }
  }
  /** Checks the status of a publication again once the author is signed in again; does nothing when no check is waiting. */
  function resumeStatus() {
    const paused = pausedStatus
    pausedStatus = undefined
    if (paused && !disposed) void paused()
  }
  return { busy, failure, notice, operation, pending, removing, removed, taken, remove, unpublish, publish: (options: PublishOptions = {}) => begin('publish', undefined, options), schedule: (dueAt: string, replaced?: string | null) => begin('schedule', dueAt, undefined, replaced), retry, cancelSchedule, resumeStatus,
    dispose() { disposed = true; stopStatus() } }
}