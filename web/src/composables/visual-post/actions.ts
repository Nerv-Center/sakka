/** Publish and schedule the exact saved head selected by the action; later typing stays private. */
import { ref, shallowRef } from 'vue'
import { cancelPostSchedule, deletePostDocument, getPostPublication, publishPostDocument, schedulePostDocument, type PublicationOperation } from '../../api/post-documents'
import type { VisualPostDocument } from '../useVisualPostDocument'
import type { SaveCreationContext } from '../../editor/visual/save-flight'
import { toErrorMessage } from '../../utils/error'
type PendingAction = { kind: 'publish' | 'delete'; postId: string; revision: string; requestId: string }
  | { kind: 'schedule'; postId: string; revision: string; requestId: string; dueAt: string; scheduleVersion: string | null }
export function createDocumentActions(owner: VisualPostDocument, location: () => SaveCreationContext,
  transport: { publish?: typeof publishPostDocument; schedule?: typeof schedulePostDocument; cancel?: typeof cancelPostSchedule; status?: typeof getPostPublication; remove?: typeof deletePostDocument } = {}) {
  const busy = ref(false), error = ref(''), message = ref(''), operation = shallowRef<PublicationOperation>(), pending = shallowRef<PendingAction>()
  const removing = ref(false), removed = ref(false)
  let disposed = false, statusEpoch = 0, statusTimer: ReturnType<typeof setTimeout> | undefined
  function stopStatus() { statusEpoch++; if (statusTimer !== undefined) clearTimeout(statusTimer); statusTimer = undefined }
  function publicationResult(flight: Extract<PendingAction, { kind: 'publish' | 'delete' }>, result: PublicationOperation) {
    operation.value = result
    const deletion = flight.kind === 'delete', waiting = result.status === 'queued' || result.status === 'building'
    if (deletion) removing.value = waiting
    if (result.status === 'succeeded') {
      message.value = deletion ? 'Article deleted' : 'Article published'
      if (deletion) removed.value = true
      else if (owner.saved.value?.postId === flight.postId) owner.saved.value = { ...owner.saved.value, publishedRevision: flight.revision }
    } else if (result.status === 'failed' || result.status === 'interrupted') {
      message.value = deletion ? `Deletion ${result.status}. Try deleting again.` : `Publication ${result.status}. Try publishing again.`
    } else message.value = deletion ? result.status === 'building' ? 'Deleting article…' : 'Deletion queued'
      : result.status === 'building' ? 'Publishing article…' : 'Publication queued'
    return waiting
  }
  function trackPublication(flight: Extract<PendingAction, { kind: 'publish' | 'delete' }>, result: PublicationOperation) {
    stopStatus()
    const epoch = statusEpoch
    if (!publicationResult(flight, result)) return
    async function poll() {
      try {
        const latest = await (transport.status ?? getPostPublication)(flight.postId, result.id)
        if (disposed || statusEpoch !== epoch) return
        if (!publicationResult(flight, latest)) return
      } catch (reason) {
        if (disposed || statusEpoch !== epoch) return
        const status = reason && typeof reason === 'object' && 'status' in reason ? reason.status : undefined
        if (status === 403 || status === 404) { message.value = flight.kind === 'delete' ? 'Deletion status is unavailable. Reopen the article to check it.' : 'Publication status is unavailable. Reopen the article to check it.'; return }
        message.value = flight.kind === 'delete' ? 'Deletion status is unavailable. Checking again…' : 'Publication status is unavailable. Checking again…'
      }
      statusTimer = setTimeout(() => { void poll() }, 2000)
    }
    statusTimer = setTimeout(() => { void poll() }, 2000)
  }
  async function capture(): Promise<{ postId: string; revision: string } | undefined> {
    if (owner.pendingSave.value) { error.value = 'Retry the pending save before publishing or scheduling.'; return }
    if (owner.conflict.value) { error.value = 'Review the newer saved version first.'; return }
    if (!owner.saved.value || owner.dirty.value) {
      const result = await owner.save(location())
      if (!result || result.kind !== 'saved' || !owner.saved.value || owner.pendingSave.value) { error.value = owner.error.value || 'The article could not be saved.'; return }
      return { postId: owner.saved.value.postId, revision: result.ack.serverRevision }
    }
    return { postId: owner.saved.value.postId, revision: owner.saved.value.draftRevision }
  }
  async function send() {
    const flight = pending.value
    if (!flight || disposed) return
    try {
      if (flight.kind !== 'schedule') {
        const request = flight.kind === 'delete' ? transport.remove ?? deletePostDocument : transport.publish ?? publishPostDocument
        const result = await request(flight.postId, flight.revision, flight.requestId)
        if (disposed) return
        trackPublication(flight, result)
      } else {
        const result = await (transport.schedule ?? schedulePostDocument)(flight.postId, flight.revision, flight.scheduleVersion, flight.dueAt, flight.requestId)
        if (disposed) return
        if (owner.saved.value?.postId === flight.postId) owner.saved.value = { ...owner.saved.value, schedule: result }
        message.value = `Scheduled for ${new Date(result.dueAt).toLocaleString()}`
      }
      pending.value = undefined
    } catch (reason) {
      if (disposed) return
      const status = reason && typeof reason === 'object' && 'status' in reason ? reason.status : undefined
      if (typeof status === 'number' && [400, 403, 404, 409, 413, 422].includes(status)) { pending.value = undefined; if (flight.kind === 'delete') removing.value = false }
      error.value = flight.kind === 'delete' ? `Deletion not confirmed. ${toErrorMessage(reason)}` : `Article saved. ${toErrorMessage(reason)}`
    }
  }
  async function begin(kind: 'publish' | 'schedule', dueAt?: string) {
    if (busy.value || disposed || removing.value || removed.value) return
    if (pending.value) { error.value = 'Retry the pending publication or schedule request.'; return }
    busy.value = true; error.value = ''; message.value = ''
    try {
      const captured = await capture()
      if (!captured || disposed) return
      const requestId = crypto.randomUUID()
      if (kind === 'schedule') {
        if (!dueAt || !Number.isFinite(Date.parse(dueAt))) { error.value = 'Choose a publication date and time.'; return }
        pending.value = { ...captured, requestId, kind, dueAt: new Date(dueAt).toISOString(), scheduleVersion: owner.saved.value?.schedule?.version ?? null }
      } else pending.value = { ...captured, requestId, kind }
      await send()
    } finally { busy.value = false }
  }
  async function retry() { if (busy.value || disposed) return; busy.value = true; error.value = ''; try { await send() } finally { busy.value = false } }
  async function remove() {
    const saved = owner.saved.value
    if (!saved || disposed || busy.value || removing.value || removed.value) return
    if (pending.value || owner.pendingSave.value || owner.busy.value) { error.value = 'Resolve the pending request before deleting the article.'; return }
    busy.value = true; removing.value = true; error.value = ''; message.value = ''
    pending.value = { kind: 'delete', postId: saved.postId, revision: saved.draftRevision, requestId: crypto.randomUUID() }
    try { await send() } finally { busy.value = false }
  }
  async function cancelSchedule() {
    const saved = owner.saved.value
    if (!saved?.schedule || busy.value || disposed || removing.value || removed.value) return
    busy.value = true; error.value = ''
    try {
      const schedule = await (transport.cancel ?? cancelPostSchedule)(saved.postId, saved.schedule.version)
      if (!disposed && owner.saved.value?.postId === saved.postId) { owner.saved.value = { ...owner.saved.value, schedule }; message.value = 'Schedule cancelled' }
    } catch (reason) { if (!disposed) error.value = toErrorMessage(reason) }
    finally { busy.value = false }
  }
  return { busy, error, message, operation, pending, removing, removed, remove, publish: () => begin('publish'), schedule: (dueAt: string) => begin('schedule', dueAt), retry, cancelSchedule,
    dispose() { disposed = true; stopStatus() } }
}