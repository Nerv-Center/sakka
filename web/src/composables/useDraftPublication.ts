import { reportUnsavedWork } from '@/utils/unsaved-work'
import { computed, ref, type Ref } from 'vue'
import type { PublicationOperation } from '@/api/page-editor'
import { HttpError } from '@/api/http-error'
import { toErrorMessage } from '@/utils/error'

export interface EditorState<D> { draft: D; revision: number; published_revision?: number | null; publication?: PublicationOperation | null; public_url?: string }
export interface DraftApi<D> {
  get: (key: string) => Promise<EditorState<D>>
  save: (key: string, draft: D, revision: number) => Promise<EditorState<D>>
  publish: (key: string, revision: number, requestId: string) => Promise<PublicationOperation>
  publication: (id: string) => Promise<PublicationOperation>
}
export interface PublicationOptions { saveBeforePublish?: boolean }
const clone = <T>(value: T): T => JSON.parse(JSON.stringify(value)) as T

// A single publication state machine serves document and navigation drafts.
// Accepted revisions remain fixed while subsequent local edits stay private.
export function useDraftPublication<D>(slug: string, api: DraftApi<D>, options: PublicationOptions = {}) {
  const draft = ref(null) as Ref<D | null>
  const revision = ref(0)
  const publishedRevision = ref<number | null>(null)
  const publicUrl = ref<string | undefined>()
  const loading = ref(true)
  const busy = ref<'save' | 'publish' | null>(null)
  const error = ref('')
  const publication = ref<PublicationOperation | null>(null)
  const publicationUnknown = ref(false)
  const publicationFailed = computed(() => publication.value?.status === 'failed' || publication.value?.status === 'interrupted')
  const publicationAccepted = computed(() => !!publication.value && ['queued', 'building'].includes(publication.value.status))
  let publicationTimer: ReturnType<typeof setTimeout> | undefined
  let publishAttempt: { revision: number; id: string } | undefined
  let publicationSequence = 0
  function followPublication(operation: PublicationOperation) {
    clearTimeout(publicationTimer)
    publication.value = operation
    publicationUnknown.value = false
    if (operation.status === 'succeeded') {
      publishedRevision.value = Math.max(publishedRevision.value ?? -1, operation.revision)
      if (publicUrl.value !== undefined) void refreshPublicUrl(operation.id)
    }
    if (['queued', 'building'].includes(operation.status)) {
      busy.value = 'publish'
      publicationTimer = setTimeout(() => { void checkPublication() }, 1000)
    } else { busy.value = null; publishAttempt = undefined }
  }
  async function refreshPublicUrl(id: string) {
    try {
      const state = await api.get(slug)
      if (alive && publication.value?.id === id) publicUrl.value = state.public_url
    } catch {
      // Publication is confirmed; a failed metadata refresh must not discard
      // local edits or turn it into an unknown publication.
    }
  }
  async function checkPublication() {
    const id = publication.value?.id
    if (!alive || !id) return
    const sequence = ++publicationSequence
    try {
      const result = await api.publication(id)
      if (alive && sequence === publicationSequence) followPublication(result)
    } catch {
      if (!alive || sequence !== publicationSequence) return
      publicationUnknown.value = true
      publicationTimer = setTimeout(() => { void checkPublication() }, 5000)
    }
  }
  const savedJson = ref('')
  let loadSequence = 0
  let alive = true
  const dirty = computed(() => !!draft.value && JSON.stringify(draft.value) !== savedJson.value)
  reportUnsavedWork(() => dirty.value)
  async function load() {
    const sequence = ++loadSequence
    loading.value = true; error.value = ''
    try {
      const result = await api.get(slug)
      if (!alive || sequence !== loadSequence) return false
      draft.value = clone(result.draft)
      savedJson.value = JSON.stringify(result.draft)
      revision.value = result.revision
      publishedRevision.value = result.published_revision ?? null
      publicUrl.value = result.public_url
      if (result.publication) followPublication(result.publication)
      return true
    } catch (e) { if (alive && sequence === loadSequence) error.value = toErrorMessage(e, 'Could not load draft. Reload the page to try again.') }
    finally { if (alive && sequence === loadSequence) loading.value = false }
    return false
  }
  async function persist() {
    if (!draft.value) return false
    const submitted = clone(draft.value)
    const submittedJson = JSON.stringify(submitted)
    const result = await api.save(slug, submitted, revision.value)
    if (!alive) return false
    publicUrl.value = result.public_url
    revision.value = result.revision
    publishedRevision.value = result.published_revision ?? null
    if (JSON.stringify(draft.value) === submittedJson) draft.value = clone(result.draft)
    savedJson.value = JSON.stringify(result.draft)
    return true
  }
  async function saveDraft() {
    if (busy.value) return
    busy.value = 'save'; error.value = ''
    try { await persist() }
    catch (e) { if (alive) error.value = toErrorMessage(e, 'Could not save draft. Try again.') }
    finally { if (alive) busy.value = null }
  }
  async function publish() {
    if (busy.value) return
    busy.value = 'publish'; error.value = ''
    try {
      if (!publishAttempt) {
        if (options.saveBeforePublish) {
          if (!await persist()) return
          if (dirty.value) throw new Error('Draft changed during save. Publish again.')
        } else if (dirty.value || revision.value === 0) {
          throw new Error('Save the draft before publishing.')
        }
        publishAttempt = { revision: revision.value, id: crypto.randomUUID() }
      }
      publication.value = null
      const result = await api.publish(slug, publishAttempt.revision, publishAttempt.id)
      if (!alive) return
      followPublication(result)
    } catch (e) {
      if (!alive) return
      if (!publishAttempt || (e instanceof HttpError && e.status >= 400 && e.status < 500)) {
        publishAttempt = undefined
        error.value = toErrorMessage(e, 'Could not publish draft. Try again.')
      } else {
        // The acknowledgement may have been lost after acceptance. Read status
        // without resubmitting; an explicit retry reuses the exact request ID.
        publicationUnknown.value = true
        try {
          const state = await api.get(slug)
          if (!alive) return
          if (state.publication?.revision === publishAttempt.revision) followPublication(state.publication)
          else error.value = 'Publication could not be confirmed. Retry publish to check the same request.'
        } catch { if (alive) error.value = 'Connection lost. Retry publish to check the same request.' }
      }
    } finally { if (alive && !publicationAccepted.value) busy.value = null }
  }
  function dispose() { alive = false; loadSequence++; publicationSequence++; clearTimeout(publicationTimer) }
  return { draft, revision, publishedRevision, publicUrl, publication, publicationUnknown, publicationFailed, publicationAccepted,
    loading, busy, error, dirty, load, saveDraft, publish, dispose }
}
