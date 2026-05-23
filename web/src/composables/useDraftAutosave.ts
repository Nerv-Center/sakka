import { ref, type Ref } from 'vue'
import { STORAGE_KEYS } from '@/utils/storage-keys'

interface DraftData {
  title: string
  body: string
  tags: string[]
  summary: string
  draft: boolean
  space?: string
  category?: string
  serverHash: string
  timestamp: number
}

function simpleHash(str: string): string {
  let h = 5381
  for (let i = 0; i < str.length; i++)
    h = ((h << 5) + h + str.charCodeAt(i)) | 0
  return h.toString(36)
}

interface DraftFields {
  title: Ref<string>
  body: Ref<string>
  tags: Ref<string[]>
  summary: Ref<string>
  draft: Ref<boolean>
  slug: Ref<string>
  selectedSpace: Ref<string>
  selectedCategory: Ref<string>
  isNew: Ref<boolean>
  editorView: Ref<import('@codemirror/view').EditorView | null>
}

interface UseDraftAutosaveOptions {
  /** Debounce milliseconds before the in-progress draft is persisted to
   *  localStorage after the last keystroke. Passed as a Ref so users can
   *  tune it live via Editor settings without remount. Defaults to 2000ms. */
  intervalMs?: Ref<number>
}

export function useDraftAutosave(fields: DraftFields, opts: UseDraftAutosaveOptions = {}) {
  const intervalMs = opts.intervalMs
  const pendingDraft = ref<DraftData | null>(null)
  let currentServerHash = ''
  let draftTimer: ReturnType<typeof setTimeout> | null = null

  function draftKey(): string {
    // Per-post key when the full triple is known (existing post, or a new
    // post that's been routed via /write/space/cat/slug after enterNewNoteMode).
    if (fields.slug.value && fields.selectedSpace.value && fields.selectedCategory.value) {
      return `sakka:draft:${fields.selectedSpace.value}/${fields.selectedCategory.value}/${fields.slug.value}`
    }
    // Per-(space, category) key for slug-less new-post sessions. Without this
    // scoping, a user starting a new post in space A and another in space B
    // would collide on the single STORAGE_KEYS.DRAFT_NEW key, and loadDraft
    // would clobber whichever URL-derived selectedSpace was active. Each
    // new-in-space session keeps its own draft.
    if (fields.selectedSpace.value && fields.selectedCategory.value) {
      return `sakka:draft:new:${fields.selectedSpace.value}/${fields.selectedCategory.value}`
    }
    // Fully anonymous fallback — no URL hint at all (bare /write).
    return STORAGE_KEYS.DRAFT_NEW
  }

  function persistDraft() {
    const data: DraftData = {
      title: fields.title.value,
      body: fields.body.value,
      tags: [...fields.tags.value],
      summary: fields.summary.value,
      draft: fields.draft.value,
      serverHash: currentServerHash,
      timestamp: Date.now(),
    }
    if (!fields.slug.value) {
      data.space = fields.selectedSpace.value
      data.category = fields.selectedCategory.value
    }
    try {
      localStorage.setItem(draftKey(), JSON.stringify(data))
    } catch { /* quota exceeded */ }
  }

  function scheduleAutosave() {
    if (draftTimer) clearTimeout(draftTimer)
    draftTimer = setTimeout(persistDraft, intervalMs?.value ?? 2000)
  }

  function loadDraft() {
    const key = draftKey()
    const raw = localStorage.getItem(key)
    if (!raw) return

    try {
      const data: DraftData = JSON.parse(raw)

      if (fields.isNew.value) {
        fields.title.value = data.title
        fields.body.value = data.body
        fields.tags.value = [...data.tags]
        fields.summary.value = data.summary
        fields.draft.value = data.draft
        // Only restore space/category from the draft when the caller hasn't
        // already supplied them via the URL. Otherwise the URL wins — a stale
        // draft from another space must NEVER override the user's explicit
        // navigation target.
        if (data.space && !fields.selectedSpace.value) fields.selectedSpace.value = data.space
        if (data.category && !fields.selectedCategory.value) fields.selectedCategory.value = data.category
        return
      }

      if (data.serverHash === currentServerHash) {
        const same = data.title === fields.title.value &&
          data.body === fields.body.value &&
          data.summary === fields.summary.value &&
          data.draft === fields.draft.value &&
          JSON.stringify(data.tags) === JSON.stringify(fields.tags.value)
        if (same) {
          localStorage.removeItem(key)
          return
        }
        fields.title.value = data.title
        fields.body.value = data.body
        fields.tags.value = [...data.tags]
        fields.summary.value = data.summary
        fields.draft.value = data.draft
      } else {
        pendingDraft.value = data
      }
    } catch {
      localStorage.removeItem(key)
    }
  }

  function restoreDraft() {
    if (!pendingDraft.value) return
    const data = pendingDraft.value
    fields.title.value = data.title
    fields.body.value = data.body
    fields.tags.value = [...data.tags]
    fields.summary.value = data.summary
    fields.draft.value = data.draft

    if (fields.editorView.value) {
      fields.editorView.value.dispatch({
        changes: { from: 0, to: fields.editorView.value.state.doc.length, insert: data.body },
      })
    }

    pendingDraft.value = null
  }

  function discardDraft() {
    pendingDraft.value = null
    localStorage.removeItem(draftKey())
  }

  function setServerHash(title: string, body: string) {
    currentServerHash = simpleHash(title + '\0' + body)
  }

  function clearDraft() {
    localStorage.removeItem(draftKey())
    localStorage.removeItem(STORAGE_KEYS.DRAFT_NEW)
  }

  function cancelPending() {
    if (draftTimer) { clearTimeout(draftTimer); draftTimer = null }
  }

  function cleanup() {
    if (draftTimer) clearTimeout(draftTimer)
  }

  return {
    pendingDraft,
    draftKey,
    scheduleAutosave,
    loadDraft,
    restoreDraft,
    discardDraft,
    setServerHash,
    clearDraft,
    cancelPending,
    cleanup,
  }
}
