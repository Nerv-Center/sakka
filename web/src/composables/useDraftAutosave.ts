import { ref, type Ref } from 'vue'
import type { StoredState } from './useEditorState'
import { applyEditorForm, readEditorForm, type EditorForm, type EditorFormRefs } from '@/editor/editor-form'
import { TEXT_COPY_PREFIX } from '@/editor/visual/recovery-purge'

type DraftData = Partial<EditorForm> & Pick<EditorForm, 'title' | 'body' | 'tags' | 'summary' | 'draft'> & {
  space?: string
  category?: string
  serverHash: string
  timestamp: number
  /** What the server had when the copy was made. Copies of new posts and older copies have none. */
  base?: StoredState
  /** What the form had in the saves since then that got no answer. */
  unconfirmed?: StoredState[]
}
interface DraftFields extends EditorFormRefs {
  slug: Ref<string>
  selectedSpace: Ref<string>
  selectedCategory: Ref<string>
  isNew: Ref<boolean>
  /** Draft state, publish time and visibility as the editor loaded or last saved them. */
  stored: Ref<StoredState | null>
  /** What the form had in each save since then that got no answer. */
  unconfirmed: Ref<StoredState[]>
  /** Whether the user may change only a part of the post. */
  limitedEditing: Ref<boolean>
  /** Whether readers see the post now, as the server has it. */
  isPublic: () => boolean
  /** Whether posts in the space save without a button. */
  savesItself: () => boolean
  editorView: Ref<import('@codemirror/view').EditorView | null>
}
interface UseDraftAutosaveOptions {
  /** Captured for the lifetime of this document; never follows another login. */
  accountId: string | number | null
  intervalMs?: Ref<number>
}
function simpleHash(str: string): string {
  let h = 5381
  for (let i = 0; i < str.length; i++) h = ((h << 5) + h + str.charCodeAt(i)) | 0
  return h.toString(36)
}
function validBase(value: unknown): value is StoredState {
  if (!value || typeof value !== 'object') return false
  const { draft, publishAt, visibility } = value as Record<string, unknown>
  return typeof draft === 'boolean' && typeof visibility === 'string' && (publishAt === null || typeof publishAt === 'string')
}
function validDraft(value: unknown, fields: EditorFormRefs): value is DraftData {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return false
  const data = value as Record<string, unknown>
  if (typeof data.serverHash !== 'string' || typeof data.timestamp !== 'number') return false
  for (const key of ['title', 'body', 'summary']) if (typeof data[key] !== 'string') return false
  if (typeof data.draft !== 'boolean' || !Array.isArray(data.tags) || !data.tags.every(t => typeof t === 'string')) return false
  if (data.base !== undefined && !validBase(data.base)) return false
  if (data.unconfirmed !== undefined && !(Array.isArray(data.unconfirmed) && data.unconfirmed.every(validBase))) return false
  const nullable = new Set(['publishAt', 'parentCategory', 'parentSlug', 'license', 'cover'])
  for (const [key, initial] of Object.entries(readEditorForm(fields))) {
    if (!(key in data) || key === 'tags') continue
    const v = data[key]
    if (nullable.has(key) ? v !== null && typeof v !== 'string' : typeof v !== typeof initial) return false
  }
  return ['space', 'category'].every(key => data[key] === undefined || typeof data[key] === 'string')
}

export function useDraftAutosave(fields: DraftFields, opts: UseDraftAutosaveOptions) {
  const pendingDraft = ref<DraftData | null>(null)
  const prefix = opts.accountId == null ? '' : `${TEXT_COPY_PREFIX}v2:${encodeURIComponent(String(opts.accountId))}:`
  let currentServerHash = ''
  /** The stored copy that this page wrote or took into its form. */
  let ownCopy: string | null = null
  let pendingCopy: string | null = null
  let draftTimer: ReturnType<typeof setTimeout> | null = null
  function draftKey(): string {
    if (!prefix) return ''
    const space = encodeURIComponent(fields.selectedSpace.value)
    const category = encodeURIComponent(fields.selectedCategory.value)
    if (fields.slug.value && space && category) return `${prefix}${space}/${category}/${encodeURIComponent(fields.slug.value)}`
    return space && category ? `${prefix}new:${space}/${category}` : `${prefix}new`
  }
  function cancelPending() {
    if (draftTimer !== null) clearTimeout(draftTimer)
    draftTimer = null
  }
  function persistDraft(): boolean {
    cancelPending()
    const key = draftKey()
    if (!key) return false
    const data: DraftData = { ...readEditorForm(fields), serverHash: currentServerHash, timestamp: Date.now(), base: fields.stored.value ?? undefined, unconfirmed: fields.unconfirmed.value }
    if (!fields.slug.value) { data.space = fields.selectedSpace.value; data.category = fields.selectedCategory.value }
    const copy = JSON.stringify(data)
    try { localStorage.setItem(key, copy); ownCopy = copy; return true }
    catch { return false }
  }
  function scheduleAutosave() {
    cancelPending()
    draftTimer = setTimeout(persistDraft, opts.intervalMs?.value ?? 2000)
  }
  /**
   * The copy as the form takes it. Of visibility, draft state and time it brings only what the user had changed: the
   * rest may be older than what the server has. Where posts save by themselves, only the buttons and the server change
   * whether and when a post is public, so it keeps its draft state and its time. Elsewhere a copy does not take a public
   * post away from its readers, and does not publish a draft: the server may have it as one because a save got no answer.
   */
  function takenFrom(data: DraftData): DraftData {
    if (fields.isNew.value) return data
    const changed = (key: keyof StoredState) => data.base !== undefined &&
      [data.base, ...data.unconfirmed ?? []].some(known => data[key] !== known[key])
    const taken = { ...data, visibility: changed('visibility') ? data.visibility : fields.visibility.value }
    if (fields.savesItself()) return { ...taken, draft: fields.draft.value, publishAt: fields.publishAt.value }
    return {
      ...taken, draft: !fields.isPublic() && (fields.draft.value || (changed('draft') && data.draft)),
      publishAt: changed('publishAt') ? data.publishAt : fields.publishAt.value,
    }
  }
  /** Puts the copy into the form, without the fields that the user may no longer change. */
  function applyCopy(data: DraftData) {
    const taken = takenFrom(data), { title, body, publishAt, draft, versionNote } = taken
    applyEditorForm(fields, fields.limitedEditing.value ? { title, body, publishAt, draft, versionNote } : taken)
  }
  function loadDraft() {
    pendingDraft.value = null
    const key = draftKey()
    if (!key) return
    try {
      const raw = localStorage.getItem(key)
      if (!raw) return
      const data: unknown = JSON.parse(raw)
      if (!validDraft(data, fields)) return
      const taken = takenFrom(data)
      if (fields.isNew.value || data.serverHash === currentServerHash) {
        const same = Object.entries(readEditorForm(fields)).every(([k, v]) =>
          !(k in taken) || JSON.stringify(taken[k as keyof DraftData]) === JSON.stringify(v))
        if (!fields.isNew.value && same) { localStorage.removeItem(key); return }
        applyCopy(data)
        ownCopy = raw
        if (fields.isNew.value) {
          if (data.space && !fields.selectedSpace.value) fields.selectedSpace.value = data.space
          if (data.category && !fields.selectedCategory.value) fields.selectedCategory.value = data.category
        }
      } else { pendingDraft.value = data; pendingCopy = raw }
    } catch { /* Unavailable storage or corrupt recovery must not prevent opening a post. */ }
  }
  function restoreDraft() {
    if (!pendingDraft.value) return
    const data = pendingDraft.value
    applyCopy(data)
    ownCopy = pendingCopy
    fields.editorView.value?.dispatch({
      changes: { from: 0, to: fields.editorView.value.state.doc.length, insert: data.body },
    })
    pendingDraft.value = null
  }
  function clearDraft(key = draftKey()) {
    cancelPending()
    if (!key || !prefix || !key.startsWith(prefix)) return
    try { localStorage.removeItem(key) } catch { /* Storage may be disabled. */ }
  }
  /** Removes the copy this page wrote or took. One that is still offered, or that another tab wrote, stays. */
  function dropOwnCopy() {
    cancelPending()
    const key = draftKey()
    try { if (ownCopy !== null && localStorage.getItem(key) === ownCopy) localStorage.removeItem(key) } catch { /* Storage may be disabled. */ }
  }
  function discardDraft() { pendingDraft.value = null; clearDraft() }
  function setServerHash(title: string, body: string, saved?: EditorForm) {
    currentServerHash = simpleHash(saved ? JSON.stringify(saved) : title + '\0' + body)
  }
  function flush() { return draftTimer === null || persistDraft() }
  function cleanup() { flush(); cancelPending() }
  return { pendingDraft, draftKey, persistDraft, scheduleAutosave, loadDraft, restoreDraft,
    discardDraft, setServerHash, clearDraft, dropOwnCopy, cancelPending, flush, cleanup }
}
