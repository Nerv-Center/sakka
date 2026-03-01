<script setup lang="ts">
import { ref, computed, watch, onMounted, onBeforeUnmount, nextTick, defineAsyncComponent, type Component } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { EditorState } from '@codemirror/state'
import { EditorView, keymap, lineNumbers } from '@codemirror/view'
import { defaultKeymap, history, historyKeymap } from '@codemirror/commands'
import { oneDark } from '@codemirror/theme-one-dark'
import { markdown } from '@codemirror/lang-markdown'
import { MergeView } from '@codemirror/merge'
import { gutterDiffExtension, setBaseline } from '../editor/gutterDiff'
import { typstLanguage } from '../editor/typstHighlight'
import { typstAutocomplete } from '../editor/typstAutocomplete'
import {
  getPost, createPost, updatePost, deletePost,
  listSpaces, listCategories, listTags, preview as apiPreview,
  getPostHistory, getPostVersion,
  listMedia, uploadMedia,
} from '../api/client'
import type { VersionEntry, VersionContent, MediaEntry } from '../api/types'
import MediaPickerModal from '../components/MediaPickerModal.vue'
import LayoutPanel from '../components/editor/LayoutPanel.vue'
import { useLocale } from '../composables/useLocale'
import { useEditorState } from '../composables/useEditorState'
import { useEditorLayout } from '../composables/useEditorLayout'
import { EDITOR_BLOCKS } from '../editor/blocks'

const { formatRelative } = useLocale()

// --- Editor state (shared with blocks) ---
const es = useEditorState()
const {
  title, summary, tags, selectedSpace, selectedCategory,
  customSlug, slugManuallyEdited, slugEditing, slug, date,
  draft, body, versionNote,
  allSpaces, categories, allTags,
  isNew, isEditing, effectiveSlug, init: initState, loadPost, reset: resetState,
} = es

// --- Block layout ---
const { headerBlocks, panelBlocks, layoutEditMode, reorderBlock } = useEditorLayout()

// Resolve block components (cached)
const blockComponents = new Map<string, Component>()
for (const def of EDITOR_BLOCKS) {
  blockComponents.set(def.key, defineAsyncComponent(def.component))
}
function getBlockComponent(key: string): Component | undefined {
  return blockComponents.get(key)
}
function getBlockDef(key: string) {
  return EDITOR_BLOCKS.find(b => b.key === key)
}

const route = useRoute()
const router = useRouter()

// --- Route params ---
const paramSpace = route.params.space as string | undefined
const paramCategory = route.params.category as string | undefined
const paramSlug = route.params.slug as string | undefined

// Initialize shared state from route params
initState({ space: paramSpace, category: paramCategory, slug: paramSlug })
const defaultBody = '#import "sakka.typ": youtube, web-img, accordion, sort-table\n\n'
if (isNew.value) body.value = defaultBody

// --- UI state ---
const loading = ref(!isNew.value)
const saving = ref(false)
const error = ref('')
const saveStatus = ref<'idle' | 'saved' | 'unsaved'>('idle')
const activePanel = ref<string | null>(null)
const previewHtml = ref('')
const previewSrcdoc = computed(() =>
  `<!DOCTYPE html><html><head><meta charset="utf-8"><style>body{font-family:system-ui,sans-serif;padding:1.5rem;max-width:none;margin:0;line-height:1.6}img{max-width:100%}</style></head><body>${previewHtml.value}</body></html>`
)
const previewStatus = ref<'idle' | 'compiling' | 'ok' | 'error'>('idle')
const historyEntries = ref<VersionEntry[]>([])
const historyLoading = ref(false)
const diffMode = ref(false)
const diffVersionId = ref<string | null>(null)
const diffVersionLabel = ref('')
const diffVersionData = ref<VersionContent | null>(null)
const diffLoading = ref(false)
const restoringVersion = ref(false)
const diffOldLeft = ref(localStorage.getItem('sakka_diff_side') !== 'new-left')
const showMediaPicker = ref(false)
const allMedia = ref<MediaEntry[]>([])
const mediaLoading = ref(false)

// Panel convenience computeds
const showPreview = computed(() => activePanel.value === 'preview')
const showHistory = computed(() => activePanel.value === 'history')
const showPostMedia = computed(() => activePanel.value === 'media')

function togglePanel(id: string) {
  if (id !== 'layout' && layoutEditMode.value) {
    layoutEditMode.value = false
  }
  activePanel.value = activePanel.value === id ? null : id
}

function toggleLayoutMode() {
  layoutEditMode.value = !layoutEditMode.value
  if (layoutEditMode.value) {
    activePanel.value = 'layout'
  } else if (activePanel.value === 'layout') {
    activePanel.value = null
  }
}

// --- Header drag (layout edit mode) ---
let headerDragKey = ''
let headerDragOverIndex = -1

function handleHeaderDragStart(key: string, e: DragEvent) {
  headerDragKey = key
  e.dataTransfer!.effectAllowed = 'move'
  e.dataTransfer!.setData('text/plain', key)
}

function handleHeaderDragOver(index: number, e: DragEvent) {
  if (!headerDragKey) return
  e.preventDefault()
  e.dataTransfer!.dropEffect = 'move'
  headerDragOverIndex = index
}

function handleHeaderDrop(index: number) {
  if (!headerDragKey) return
  reorderBlock(headerDragKey, 'header', index)
  headerDragKey = ''
  headerDragOverIndex = -1
}

function handleHeaderDragEnd() {
  headerDragKey = ''
  headerDragOverIndex = -1
}

// --- CodeMirror ---
const editorRef = ref<HTMLElement | null>(null)
let editorView: EditorView | null = null
let previewTimer: ReturnType<typeof setTimeout> | null = null
let draftTimer: ReturnType<typeof setTimeout> | null = null
let ready = false

// --- MergeView ---
const mergeRef = ref<HTMLElement | null>(null)
let mergeView: MergeView | null = null

const canSave = computed(() =>
  title.value.trim() !== '' &&
  selectedSpace.value !== '' &&
  selectedCategory.value !== '' &&
  effectiveSlug.value !== '' &&
  !saving.value &&
  !(isEditing.value && saveStatus.value === 'saved')
)

// --- Autosave to localStorage ---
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

const pendingDraft = ref<DraftData | null>(null)
let currentServerHash = ''

function simpleHash(str: string): string {
  let h = 5381
  for (let i = 0; i < str.length; i++)
    h = ((h << 5) + h + str.charCodeAt(i)) | 0
  return h.toString(36)
}

function draftKey(): string {
  if (slug.value && selectedSpace.value && selectedCategory.value) {
    return `sakka:draft:${selectedSpace.value}/${selectedCategory.value}/${slug.value}`
  }
  return 'sakka:draft:new'
}

function saveDraft() {
  const data: DraftData = {
    title: title.value,
    body: body.value,
    tags: [...tags.value],
    summary: summary.value,
    draft: draft.value,
    serverHash: currentServerHash,
    timestamp: Date.now(),
  }
  if (!slug.value) {
    data.space = selectedSpace.value
    data.category = selectedCategory.value
  }
  try {
    localStorage.setItem(draftKey(), JSON.stringify(data))
  } catch { /* quota exceeded — ignore */ }
}

function scheduleDraftSave() {
  if (draftTimer) clearTimeout(draftTimer)
  draftTimer = setTimeout(saveDraft, 2000)
}

function loadDraft() {
  const key = draftKey()
  const raw = localStorage.getItem(key)
  if (!raw) return

  try {
    const data: DraftData = JSON.parse(raw)

    if (isNew.value) {
      // New post: always silently restore
      title.value = data.title
      body.value = data.body
      tags.value = [...data.tags]
      summary.value = data.summary
      draft.value = data.draft
      if (data.space) selectedSpace.value = data.space
      if (data.category) selectedCategory.value = data.category
      saveStatus.value = 'unsaved'
      return
    }

    // Existing post: check for conflict
    if (data.serverHash === currentServerHash) {
      // Hash matches — but is the draft actually different from what we loaded?
      const same = data.title === title.value &&
        data.body === body.value &&
        data.summary === summary.value &&
        data.draft === draft.value &&
        JSON.stringify(data.tags) === JSON.stringify(tags.value)
      if (same) {
        // Stale draft — discard it
        localStorage.removeItem(key)
        return
      }
      // No conflict — silently restore
      title.value = data.title
      body.value = data.body
      tags.value = [...data.tags]
      summary.value = data.summary
      draft.value = data.draft
      saveStatus.value = 'unsaved'
    } else {
      // Conflict — show banner, let user decide
      pendingDraft.value = data
    }
  } catch {
    // Corrupt data — remove it
    localStorage.removeItem(key)
  }
}

function restoreDraft() {
  if (!pendingDraft.value) return
  const data = pendingDraft.value
  title.value = data.title
  body.value = data.body
  tags.value = [...data.tags]
  summary.value = data.summary
  draft.value = data.draft

  if (editorView) {
    editorView.dispatch({
      changes: { from: 0, to: editorView.state.doc.length, insert: data.body },
    })
  }

  pendingDraft.value = null
  saveStatus.value = 'unsaved'
}

function discardDraft() {
  pendingDraft.value = null
  localStorage.removeItem(draftKey())
}

// --- Load spaces + categories ---
onMounted(async () => {
  // Non-blocking: fetch tags for autocomplete
  listTags().then(t => { allTags.value = t }).catch(() => {})

  try {
    allSpaces.value = await listSpaces()

    // If space is set (from route or selection), load its categories
    if (selectedSpace.value) {
      categories.value = await listCategories(selectedSpace.value)
    }

    // Load existing post if editing
    if (paramSpace && paramCategory && paramSlug) {
      const post = await getPost(paramSpace, paramCategory, paramSlug)
      loadPost(post, paramSlug)
      currentServerHash = simpleHash(post.title + '\0' + post.body)
    }

    // Check for a saved draft in localStorage
    loadDraft()
  } catch (e: any) {
    error.value = e.message || 'Failed to load'
  } finally {
    loading.value = false
    await nextTick()
    initEditor()
    ready = true
  }

  window.addEventListener('keydown', handleKeydown)
})

// When space changes, reload categories
watch(selectedSpace, async (sb) => {
  if (!sb) {
    categories.value = []
    selectedCategory.value = ''
    return
  }
  try {
    categories.value = await listCategories(sb)
    // Reset category if not in new list
    if (!categories.value.some(c => c.slug === selectedCategory.value)) {
      selectedCategory.value = ''
    }
  } catch {
    categories.value = []
  }
})

// --- CodeMirror init ---
function initEditor() {
  if (!editorRef.value || editorView) return

  const state = EditorState.create({
    doc: body.value,
    extensions: [
      lineNumbers(),
      history(),
      keymap.of([
        { key: 'Mod-s', run: () => { save(); return true }, preventDefault: true },
        ...defaultKeymap,
        ...historyKeymap,
      ]),
      ...typstLanguage(),
      typstAutocomplete(),
      oneDark,
      EditorView.updateListener.of((update) => {
        if (update.docChanged) {
          body.value = update.state.doc.toString()
          markDirty()
          schedulePreview()
        }
      }),
      gutterDiffExtension(),
      EditorView.theme({
        '&': { height: '100%' },
        '.cm-scroller': { overflow: 'auto' },
      }),
    ],
  })

  editorView = new EditorView({
    state,
    parent: editorRef.value,
  })
}

onBeforeUnmount(() => {
  window.removeEventListener('keydown', handleKeydown)
  layoutEditMode.value = false
  editorView?.destroy()
  destroyMergeView()
  if (previewTimer) clearTimeout(previewTimer)
  if (draftTimer) clearTimeout(draftTimer)
  resetState()
})

// --- Dirty tracking ---
function markDirty() {
  if (saveStatus.value !== 'unsaved') {
    saveStatus.value = 'unsaved'
  }
  scheduleDraftSave()
}

// Mark dirty on frontmatter changes (ready is set after init to avoid false triggers)
watch([title, selectedSpace, selectedCategory, date, tags, draft, summary, customSlug, slugEditing], () => {
  if (ready) markDirty()
}, { deep: true })

// --- Preview ---
function schedulePreview() {
  if (!showPreview.value) return
  if (previewTimer) clearTimeout(previewTimer)
  previewTimer = setTimeout(() => compilePreview(), 400)
}

async function compilePreview() {
  const src = body.value
  if (!src.trim()) {
    previewHtml.value = '<p style="color:#999">Write something to see a preview...</p>'
    previewStatus.value = 'idle'
    return
  }

  previewStatus.value = 'compiling'
  try {
    const result = await apiPreview({ body: src })
    previewHtml.value = result.html
    previewStatus.value = 'ok'
  } catch (e: any) {
    const msg = (e.message || 'Preview failed')
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
    previewHtml.value = `<p style="color:#e53e3e">${msg}</p>`
    previewStatus.value = 'error'
  }
}

// --- Panel switching ---
watch(activePanel, (id, oldId) => {
  if (id === 'preview') compilePreview()
  if (id === 'history') loadHistory()
  if (oldId === 'history') exitDiffMode()
  if (id === 'media') loadMediaPanel()
})

async function loadHistory() {
  if (!selectedSpace.value || !selectedCategory.value || !slug.value) return
  historyLoading.value = true
  try {
    historyEntries.value = await getPostHistory(selectedSpace.value, selectedCategory.value, slug.value)
  } catch {
    historyEntries.value = []
  } finally {
    historyLoading.value = false
  }
}

// --- Diff mode ---

async function enterDiffMode(entry: VersionEntry) {
  if (diffMode.value && diffVersionId.value === entry.full_id) {
    exitDiffMode()
    return
  }

  const wasInDiffMode = diffMode.value
  diffLoading.value = true
  diffVersionId.value = entry.full_id
  diffVersionLabel.value = `${commitLabel(entry.message)} — ${formatTimestamp(entry.timestamp)}`

  try {
    const version = await getPostVersion(
      entry.full_id,
      selectedSpace.value,
      selectedCategory.value,
      slug.value,
    )
    diffVersionData.value = version

    // Enter diff mode only after data is ready (avoids flash)
    if (!wasInDiffMode) {
      diffMode.value = true
    }

    await nextTick()
    createMergeView()
  } catch (e: any) {
    error.value = e.message || 'Failed to load version'
    if (!wasInDiffMode) {
      diffVersionId.value = null
      diffVersionLabel.value = ''
    }
  } finally {
    diffLoading.value = false
  }
}

function createMergeView() {
  destroyMergeView()
  if (!mergeRef.value || !diffVersionData.value) return

  const sharedExtensions = [
    lineNumbers(),
    markdown(),
    oneDark,
    EditorState.readOnly.of(true),
    EditorView.editable.of(false),
    EditorView.theme({
      '&': { height: '100%' },
      '.cm-scroller': { overflow: 'auto' },
    }),
  ]

  const oldDoc = diffVersionData.value.body
  const newDoc = body.value
  const leftDoc = diffOldLeft.value ? oldDoc : newDoc
  const rightDoc = diffOldLeft.value ? newDoc : oldDoc

  mergeView = new MergeView({
    a: {
      doc: leftDoc,
      extensions: sharedExtensions,
    },
    b: {
      doc: rightDoc,
      extensions: sharedExtensions,
    },
    parent: mergeRef.value,
    highlightChanges: true,
    gutter: true,
  })
}

function destroyMergeView() {
  if (mergeView) {
    mergeView.destroy()
    mergeView = null
  }
}

function toggleDiffSide() {
  diffOldLeft.value = !diffOldLeft.value
  localStorage.setItem('sakka_diff_side', diffOldLeft.value ? 'old-left' : 'new-left')
  createMergeView()
}

function exitDiffMode() {
  diffMode.value = false
  diffVersionId.value = null
  diffVersionLabel.value = ''
  diffVersionData.value = null
  destroyMergeView()
}

function navigateDiffVersion(direction: -1 | 1) {
  if (!diffVersionId.value || historyEntries.value.length === 0) return
  const idx = historyEntries.value.findIndex(e => e.full_id === diffVersionId.value)
  if (idx < 0) return
  const next = idx + direction
  if (next < 0 || next >= historyEntries.value.length) return
  enterDiffMode(historyEntries.value[next])
}

async function handleRestore() {
  if (!diffVersionData.value) return
  if (!confirm('Restore this version? You can review the changes before saving.')) return

  restoringVersion.value = true
  try {
    title.value = diffVersionData.value.title
    body.value = diffVersionData.value.body

    if (editorView) {
      editorView.dispatch({
        changes: { from: 0, to: editorView.state.doc.length, insert: diffVersionData.value.body },
      })
    }

    exitDiffMode()
    saveStatus.value = 'unsaved'
  } catch (e: any) {
    error.value = e.message || 'Restore failed'
  } finally {
    restoringVersion.value = false
  }
}

// formatTimestamp → useLocale().formatRelative
const formatTimestamp = formatRelative

// --- Commit message parsing ---
function commitLabel(message: string): string {
  if (!message) return 'Untitled change'
  const colon = message.indexOf(':')
  return colon > 0 ? message.slice(0, colon).trim() : message
}

function commitTags(message: string): string[] {
  if (!message) return []
  const colon = message.indexOf(':')
  if (colon < 0) return []
  return message.slice(colon + 1).split(',').map(s => s.trim()).filter(Boolean)
}

function tagStyle(tag: string): string {
  switch (tag) {
    case 'title': return 'bg-blue-100 text-blue-600'
    case 'body': return 'bg-purple-100 text-purple-600'
    case 'tags': return 'bg-teal-100 text-teal-600'
    case 'summary': return 'bg-gray-200 text-gray-600'
    case 'publish': return 'bg-emerald-100 text-emerald-600'
    case 'unpublish': return 'bg-amber-100 text-amber-600'
    default: return 'bg-gray-100 text-gray-500'
  }
}



// --- Insert toolbar ---
function insertSnippet(snippet: string, cursorOffset?: number) {
  if (!editorView) return
  const { from, to } = editorView.state.selection.main
  editorView.dispatch({
    changes: { from, to, insert: snippet },
    selection: cursorOffset != null
      ? { anchor: from + cursorOffset }
      : { anchor: from + snippet.length },
  })
  editorView.focus()
  markDirty()
}

function handleMediaSelect(url: string) {
  insertSnippet(`#web-img("${url}")`)
  showMediaPicker.value = false
}

function insertYoutube() {
  insertSnippet('#youtube("")', 10)
}

function insertTable() {
  insertSnippet('#sort-table(\n  headers: ([Col 1], [Col 2]),\n  (\n    ([Data], [Data]),\n  ),\n)\n', 23)
}

function insertAccordion() {
  insertSnippet('#accordion("Title")[Content]\n', 12)
}

function insertBold() {
  if (!editorView) return
  const { from, to } = editorView.state.selection.main
  const selected = editorView.state.sliceDoc(from, to)
  if (selected) {
    const snippet = `*${selected}*`
    editorView.dispatch({
      changes: { from, to, insert: snippet },
      selection: { anchor: from + 1, head: from + 1 + selected.length },
    })
  } else {
    editorView.dispatch({
      changes: { from, to, insert: '**' },
      selection: { anchor: from + 1 },
    })
  }
  editorView.focus()
  markDirty()
}

function insertItalic() {
  if (!editorView) return
  const { from, to } = editorView.state.selection.main
  const selected = editorView.state.sliceDoc(from, to)
  if (selected) {
    const snippet = `_${selected}_`
    editorView.dispatch({
      changes: { from, to, insert: snippet },
      selection: { anchor: from + 1, head: from + 1 + selected.length },
    })
  } else {
    editorView.dispatch({
      changes: { from, to, insert: '__' },
      selection: { anchor: from + 1 },
    })
  }
  editorView.focus()
  markDirty()
}

function insertHeading() {
  if (!editorView) return
  const { from } = editorView.state.selection.main
  const line = editorView.state.doc.lineAt(from)
  const match = line.text.match(/^(=+)\s/)
  if (match) {
    // Already a heading — add one more level
    editorView.dispatch({
      changes: { from: line.from, to: line.from + match[1].length, insert: match[1] + '=' },
    })
  } else {
    // Not a heading — make it one
    editorView.dispatch({
      changes: { from: line.from, insert: '= ' },
    })
  }
  editorView.focus()
  markDirty()
}

function insertLink() {
  if (!editorView) return
  const { from, to } = editorView.state.selection.main
  const selected = editorView.state.sliceDoc(from, to)
  if (selected) {
    const snippet = `#link("url")[${selected}]\n`
    editorView.dispatch({
      changes: { from, to, insert: snippet },
      selection: { anchor: from + 7, head: from + 10 },
    })
    editorView.focus()
    markDirty()
  } else {
    insertSnippet('#link("url")[text]\n', 7)
  }
}

function handleMediaUploadInPanel(event: Event) {
  const input = event.target as HTMLInputElement
  if (!input.files?.length) return
  uploadMedia(input.files).then(entries => {
    if (entries.length > 0) {
      insertSnippet(`#web-img("${entries[0].url}")`)
      // Refresh media list
      listMedia().then(m => { allMedia.value = m }).catch(() => {})
    }
  }).catch(() => {})
  input.value = ''
}

// --- Post Media panel ---
const postMediaRefs = computed(() => {
  const patterns = [
    /web-img\("([^"]+)"\)/g,
    /image\("([^"]+)"\)/g,
  ]
  const refs = new Set<string>()
  for (const pattern of patterns) {
    for (const match of body.value.matchAll(pattern)) {
      refs.add(match[1])
    }
  }
  return refs
})

const mediaInPost = computed(() =>
  allMedia.value.filter(m =>
    postMediaRefs.value.has(m.url) || postMediaRefs.value.has(m.name)
  )
)

const mediaAvailable = computed(() =>
  allMedia.value.filter(m =>
    !postMediaRefs.value.has(m.url) && !postMediaRefs.value.has(m.name)
  )
)

function findMediaInEditor(media: MediaEntry) {
  if (!editorView) return
  const doc = editorView.state.doc.toString()
  const urlIdx = doc.indexOf(media.url)
  const idx = urlIdx !== -1 ? urlIdx : doc.indexOf(media.name)
  if (idx === -1) return
  const len = urlIdx !== -1 ? media.url.length : media.name.length
  editorView.dispatch({
    selection: { anchor: idx, head: idx + len },
    scrollIntoView: true,
  })
  editorView.focus()
}

function insertMediaFromPanel(media: MediaEntry) {
  insertSnippet(`#web-img("${media.url}")`)
}

async function loadMediaPanel() {
  mediaLoading.value = true
  try {
    allMedia.value = await listMedia()
  } catch { /* ignore */ }
  mediaLoading.value = false
}

// --- Save ---
async function save() {
  if (!canSave.value) return
  if (isEditing.value && saveStatus.value === 'saved') return

  // Cancel any pending autosave so it can't re-save after we clear
  if (draftTimer) { clearTimeout(draftTimer); draftTimer = null }

  saving.value = true
  error.value = ''

  try {
    if (isEditing.value) {
      const slugPayload = slugEditing.value && customSlug.value !== slug.value
        ? customSlug.value : undefined
      const oldDraftKey = draftKey()
      const result = await updatePost(selectedSpace.value, selectedCategory.value, slug.value, {
        title: title.value,
        slug: slugPayload,
        tags: tags.value,
        summary: summary.value || undefined,
        draft: draft.value,
        body: body.value,
        note: versionNote.value || undefined,
      })
      if (result.slug !== slug.value) {
        localStorage.removeItem(oldDraftKey)
        slug.value = result.slug
        slugEditing.value = false
        customSlug.value = ''
        router.replace(`/editor/${selectedSpace.value}/${selectedCategory.value}/${result.slug}`)
      }
    } else {
      const result = await createPost(selectedSpace.value, selectedCategory.value, {
        title: title.value,
        slug: slugManuallyEdited.value ? effectiveSlug.value : undefined,
        tags: tags.value,
        summary: summary.value || undefined,
        draft: draft.value,
        body: body.value,
      })
      // Post created — switch to edit mode
      slug.value = result.slug
      slugManuallyEdited.value = false
      customSlug.value = ''
      router.replace(`/editor/${selectedSpace.value}/${selectedCategory.value}/${result.slug}`)
    }
    saveStatus.value = 'saved'
    versionNote.value = ''

    // Clear autosave draft and update server hash
    currentServerHash = simpleHash(title.value + '\0' + body.value)
    localStorage.removeItem(draftKey())
    localStorage.removeItem('sakka:draft:new')

    // Update diff baseline to current (just-saved) content
    if (editorView) {
      editorView.dispatch({ effects: setBaseline.of(editorView.state.doc.toString()) })
    }

    // Refresh history if panel is open
    if (showHistory.value) loadHistory()
  } catch (e: any) {
    error.value = e.message || 'Save failed'
  } finally {
    saving.value = false
  }
}

// --- Keyboard shortcuts ---
function handleKeydown(e: KeyboardEvent) {
  const mod = e.ctrlKey || e.metaKey

  if (mod && !e.shiftKey && e.key === 's') {
    e.preventDefault()
    save()
    return
  }

  if (mod && e.shiftKey && e.key.toLowerCase() === 'p') {
    e.preventDefault()
    togglePanel('preview')
    return
  }

  if (mod && e.shiftKey && e.key.toLowerCase() === 'h') {
    e.preventDefault()
    if (isEditing.value) togglePanel('history')
    return
  }

  if (mod && !e.shiftKey && e.key.toLowerCase() === 'm') {
    e.preventDefault()
    showMediaPicker.value = !showMediaPicker.value
    return
  }

  if (mod && e.shiftKey && e.key.toLowerCase() === 'l') {
    e.preventDefault()
    toggleLayoutMode()
    return
  }

  if (e.key === 'Escape') {
    if (layoutEditMode.value) { layoutEditMode.value = false; activePanel.value = activePanel.value === 'layout' ? null : activePanel.value; return }
    if (showMediaPicker.value) { showMediaPicker.value = false; return }
    if (diffMode.value) { exitDiffMode(); return }
    if (activePanel.value) { activePanel.value = null; return }
  }
}

// --- Delete ---
async function handleDelete() {
  if (!isEditing.value) return
  if (!confirm(`Move "${title.value}" to trash?`)) return

  saving.value = true
  try {
    await deletePost(selectedSpace.value, selectedCategory.value, slug.value)
    router.push('/posts')
  } catch (e: any) {
    error.value = e.message || 'Delete failed'
    saving.value = false
  }
}
</script>

<template>
  <!-- Loading -->
  <template v-if="loading">
    <div class="px-8 py-5 bg-white border-b border-gray-200 shrink-0">
      <h1 class="text-xl font-semibold text-gray-900">Loading...</h1>
    </div>
    <div class="flex-1 flex items-center justify-center">
      <span class="text-sm text-gray-400">Loading post...</span>
    </div>
  </template>

  <!-- Editor -->
  <template v-else>
    <!-- Toolbar -->
    <div class="px-4 py-2 bg-white border-b border-gray-200 flex items-center gap-3 shrink-0">
      <button
        class="text-sm text-gray-500 hover:text-gray-900 bg-transparent border-none cursor-pointer flex items-center gap-1 px-2 py-1 rounded hover:bg-gray-100 transition-colors"
        @click="router.push('/posts')"
      >
        <div class="i-carbon-arrow-left text-base"></div>
        Posts
      </button>

      <div class="flex-1"></div>

      <!-- Save status -->
      <span class="text-xs text-gray-400" v-if="saveStatus === 'saved'">
        <span class="inline-block w-1.5 h-1.5 rounded-full bg-emerald-400 mr-1"></span>Saved
      </span>
      <span class="text-xs text-amber-500" v-else-if="saveStatus === 'unsaved'">
        Unsaved changes
      </span>

      <!-- Tool panel toggles -->
      <button
        class="text-xs px-2.5 py-1 rounded-md border cursor-pointer transition-colors"
        :class="activePanel === 'preview'
          ? 'border-indigo-300 text-indigo-600 bg-indigo-50'
          : 'border-gray-300 text-gray-500 bg-white hover:bg-gray-50'"
        @click="togglePanel('preview')"
      >
        Preview
      </button>

      <button
        class="text-xs px-2.5 py-1 rounded-md border cursor-pointer transition-colors flex items-center gap-1"
        :class="activePanel === 'media'
          ? 'border-indigo-300 text-indigo-600 bg-indigo-50'
          : 'border-gray-300 text-gray-500 bg-white hover:bg-gray-50'"
        @click="togglePanel('media')"
      >
        <div class="i-carbon-image text-sm"></div>
        Media
      </button>

      <button
        v-if="isEditing"
        class="text-xs px-2.5 py-1 rounded-md border cursor-pointer transition-colors flex items-center gap-1"
        :class="activePanel === 'history'
          ? 'border-indigo-300 text-indigo-600 bg-indigo-50'
          : 'border-gray-300 text-gray-500 bg-white hover:bg-gray-50'"
        @click="togglePanel('history')"
      >
        <div class="i-carbon-recently-viewed text-sm"></div>
        History
      </button>

      <!-- Block panel toggles -->
      <template v-for="bp in panelBlocks" :key="bp.key">
        <button
          class="text-xs px-2.5 py-1 rounded-md border cursor-pointer transition-colors flex items-center gap-1"
          :class="activePanel === bp.key
            ? 'border-indigo-300 text-indigo-600 bg-indigo-50'
            : 'border-gray-300 text-gray-500 bg-white hover:bg-gray-50'"
          @click="togglePanel(bp.key)"
        >
          <div :class="getBlockDef(bp.key)?.icon" class="text-sm"></div>
          {{ getBlockDef(bp.key)?.label }}
        </button>
      </template>

      <!-- Layout toggle -->
      <button
        class="text-xs px-2 py-1 rounded-md border cursor-pointer transition-colors flex items-center gap-1"
        :class="layoutEditMode
          ? 'border-amber-300 text-amber-600 bg-amber-50'
          : 'border-gray-300 text-gray-500 bg-white hover:bg-gray-50'"
        @click="toggleLayoutMode"
        title="Edit layout (Ctrl+Shift+L)"
      >
        <div class="i-carbon-settings-adjust text-sm"></div>
      </button>

      <!-- Delete (edit mode only) -->
      <button
        v-if="isEditing"
        class="text-xs px-2 py-1 rounded-md border border-gray-300 text-red-500 bg-white hover:bg-red-50 hover:border-red-300 cursor-pointer transition-colors"
        @click="handleDelete"
      >
        Delete
      </button>

      <!-- Save -->
      <button
        class="px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors disabled:opacity-50 disabled:cursor-not-allowed flex items-center gap-1.5"
        :disabled="!canSave"
        @click="save"
      >
        <div v-if="saving" class="i-carbon-renew text-base animate-spin"></div>
        {{ saving ? 'Saving...' : 'Save' }}
      </button>
    </div>

    <!-- Error -->
    <div v-if="error" class="px-6 py-2 bg-red-50 text-red-700 text-sm border-b border-red-200 flex items-center gap-2 shrink-0">
      {{ error }}
      <button class="ml-auto text-red-400 hover:text-red-600 bg-transparent border-none cursor-pointer text-xs" @click="error = ''">dismiss</button>
    </div>

    <!-- Draft recovery banner -->
    <div v-if="pendingDraft" class="px-4 py-2 bg-amber-50 border-b border-amber-200 flex items-center gap-2 shrink-0">
      <div class="i-carbon-warning-alt text-amber-500 text-base shrink-0"></div>
      <span class="text-xs text-amber-800">
        You have unsaved changes from {{ formatTimestamp(new Date(pendingDraft.timestamp).toISOString()) }}.
        The server version has changed since then.
      </span>
      <div class="flex-1"></div>
      <button
        class="px-2.5 py-1 text-xs rounded-md bg-amber-500 text-white hover:bg-amber-600 border-none cursor-pointer transition-colors"
        @click="restoreDraft"
      >
        Restore my draft
      </button>
      <button
        class="px-2.5 py-1 text-xs rounded-md border border-amber-300 text-amber-700 bg-white hover:bg-amber-50 cursor-pointer transition-colors"
        @click="discardDraft"
      >
        Discard
      </button>
    </div>

    <!-- Header-zone blocks -->
    <div class="px-6 py-4 bg-white border-b border-gray-200 shrink-0 space-y-3">
      <template v-for="(bp, index) in headerBlocks" :key="bp.key">
        <div
          class="flex items-start gap-2"
          :draggable="layoutEditMode"
          @dragstart="layoutEditMode && handleHeaderDragStart(bp.key, $event)"
          @dragover="layoutEditMode && handleHeaderDragOver(index, $event)"
          @drop="layoutEditMode && handleHeaderDrop(index)"
          @dragend="handleHeaderDragEnd"
        >
          <div
            v-if="layoutEditMode"
            class="mt-1.5 cursor-grab text-gray-300 hover:text-gray-500 shrink-0"
          >
            <div class="i-carbon-draggable text-sm"></div>
          </div>
          <div class="flex-1 min-w-0">
            <component :is="getBlockComponent(bp.key)" zone="header" />
          </div>
        </div>
      </template>
    </div>

    <!-- Insert toolbar -->
    <div class="px-4 py-1.5 bg-gray-50 border-b border-gray-200 flex items-center gap-1 shrink-0">
      <!-- Text formatting -->
      <button
        class="text-xs px-2 py-1 rounded bg-transparent border-none cursor-pointer text-gray-500 hover:text-gray-900 hover:bg-gray-200 transition-colors flex items-center gap-1"
        title="Insert heading"
        @click="insertHeading"
      >
        <div class="i-carbon-text-bold text-sm"></div>
        Heading
      </button>
      <button
        class="text-xs px-2 py-1 rounded bg-transparent border-none cursor-pointer text-gray-500 hover:text-gray-900 hover:bg-gray-200 transition-colors flex items-center gap-1"
        title="Bold"
        @click="insertBold"
      >
        <div class="i-carbon-text-bold text-sm font-black"></div>
        Bold
      </button>
      <button
        class="text-xs px-2 py-1 rounded bg-transparent border-none cursor-pointer text-gray-500 hover:text-gray-900 hover:bg-gray-200 transition-colors flex items-center gap-1 italic"
        title="Italic"
        @click="insertItalic"
      >
        <div class="i-carbon-text-italic text-sm"></div>
        Italic
      </button>

      <div class="w-px h-4 bg-gray-300 mx-1"></div>

      <!-- Components -->
      <button
        class="text-xs px-2 py-1 rounded bg-transparent border-none cursor-pointer text-gray-500 hover:text-gray-900 hover:bg-gray-200 transition-colors flex items-center gap-1"
        title="Insert table"
        @click="insertTable"
      >
        <div class="i-carbon-table text-sm"></div>
        Table
      </button>
      <button
        class="text-xs px-2 py-1 rounded bg-transparent border-none cursor-pointer text-gray-500 hover:text-gray-900 hover:bg-gray-200 transition-colors flex items-center gap-1"
        title="Insert accordion"
        @click="insertAccordion"
      >
        <div class="i-carbon-list text-sm"></div>
        Accordion
      </button>

      <div class="w-px h-4 bg-gray-300 mx-1"></div>

      <!-- Objects -->
      <button
        class="text-xs px-2 py-1 rounded bg-transparent border-none cursor-pointer text-gray-500 hover:text-gray-900 hover:bg-gray-200 transition-colors flex items-center gap-1"
        title="Insert image (Ctrl+M)"
        @click="showMediaPicker = true"
      >
        <div class="i-carbon-image text-sm"></div>
        Image
      </button>
      <button
        class="text-xs px-2 py-1 rounded bg-transparent border-none cursor-pointer text-gray-500 hover:text-gray-900 hover:bg-gray-200 transition-colors flex items-center gap-1"
        title="Insert link"
        @click="insertLink"
      >
        <div class="i-carbon-link text-sm"></div>
        Link
      </button>
      <button
        class="text-xs px-2 py-1 rounded bg-transparent border-none cursor-pointer text-gray-500 hover:text-gray-900 hover:bg-gray-200 transition-colors flex items-center gap-1"
        title="Insert YouTube embed"
        @click="insertYoutube"
      >
        <div class="i-carbon-video text-sm"></div>
        YouTube
      </button>
    </div>

    <!-- Editor + Preview + History -->
    <div class="flex-1 flex overflow-hidden">
      <!-- Normal editor (hidden in diff mode, preserved) -->
      <div ref="editorRef" class="flex-1 overflow-hidden" v-show="!diffMode"></div>

      <!-- Diff view -->
      <div v-if="diffMode" class="flex-1 flex flex-col overflow-hidden">
        <!-- Diff banner -->
        <div class="px-4 py-2 bg-gray-800 border-b border-gray-700 flex items-center gap-2 shrink-0">
          <button
            class="text-gray-400 hover:text-white bg-transparent border-none cursor-pointer p-1 rounded hover:bg-gray-700 transition-colors disabled:opacity-30 disabled:cursor-not-allowed"
            :disabled="!historyEntries.length || historyEntries.findIndex(e => e.full_id === diffVersionId) <= 0"
            @click="navigateDiffVersion(-1)"
            title="Newer version"
          >
            <div class="i-carbon-chevron-up text-sm"></div>
          </button>
          <button
            class="text-gray-400 hover:text-white bg-transparent border-none cursor-pointer p-1 rounded hover:bg-gray-700 transition-colors disabled:opacity-30 disabled:cursor-not-allowed"
            :disabled="!historyEntries.length || historyEntries.findIndex(e => e.full_id === diffVersionId) >= historyEntries.length - 1"
            @click="navigateDiffVersion(1)"
            title="Older version"
          >
            <div class="i-carbon-chevron-down text-sm"></div>
          </button>

          <div class="text-sm text-gray-300 truncate flex-1">
            <span class="text-white font-medium">{{ diffVersionLabel }}</span>
          </div>

          <button
            class="px-2.5 py-1 text-xs rounded-md bg-amber-500 text-white hover:bg-amber-600 transition-colors disabled:opacity-50 cursor-pointer border-none flex items-center gap-1"
            :disabled="restoringVersion"
            @click="handleRestore"
          >
            <div v-if="restoringVersion" class="i-carbon-renew text-sm animate-spin"></div>
            {{ restoringVersion ? 'Loading...' : 'Load this version' }}
          </button>

          <button
            class="text-gray-400 hover:text-white bg-transparent border-none cursor-pointer p-1 rounded hover:bg-gray-700 transition-colors"
            @click="toggleDiffSide"
            title="Swap sides"
          >
            <div class="i-carbon-arrows-horizontal text-sm"></div>
          </button>

          <button
            class="text-gray-400 hover:text-white bg-transparent border-none cursor-pointer p-1 rounded hover:bg-gray-700 transition-colors"
            @click="exitDiffMode"
            title="Close diff (Esc)"
          >
            <div class="i-carbon-close text-sm"></div>
          </button>
        </div>

        <!-- Side labels -->
        <div class="flex shrink-0 border-b border-gray-700">
          <div class="flex-1 px-3 py-1 text-[11px] text-gray-400 bg-gray-900 border-r border-gray-700">{{ diffOldLeft ? 'Old version' : 'Current content' }}</div>
          <div class="flex-1 px-3 py-1 text-[11px] text-gray-400 bg-gray-900">{{ diffOldLeft ? 'Current content' : 'Old version' }}</div>
        </div>

        <!-- MergeView container -->
        <div ref="mergeRef" class="flex-1 overflow-hidden"></div>
      </div>

      <!-- Preview pane (hidden in diff mode) -->
      <div
        v-if="showPreview && !diffMode"
        class="w-1/2 border-l border-gray-200 bg-white overflow-y-auto"
      >
        <div class="px-3 py-1.5 border-b border-gray-100 text-xs text-gray-400 flex items-center gap-2 shrink-0">
          Preview
          <span v-if="previewStatus === 'compiling'" class="text-amber-500">Compiling...</span>
          <span v-else-if="previewStatus === 'error'" class="text-red-500">Error</span>
        </div>
        <iframe
          :srcdoc="previewSrcdoc"
          sandbox="allow-same-origin"
          class="w-full flex-1 border-none bg-white"
          style="min-height: 200px"
        ></iframe>
      </div>

      <!-- Post Media pane -->
      <div
        v-if="showPostMedia && !diffMode"
        class="w-80 border-l border-gray-200 bg-white flex flex-col shrink-0"
      >
        <div class="px-3 py-1.5 border-b border-gray-100 text-xs text-gray-400 flex items-center gap-2 shrink-0">
          Post Media
          <span v-if="mediaLoading" class="text-amber-500">Loading...</span>
        </div>

        <div v-if="mediaLoading" class="flex-1 flex items-center justify-center">
          <span class="text-xs text-gray-400">Loading media...</span>
        </div>

        <div v-else class="flex-1 overflow-y-auto p-3">
          <!-- Referenced in this post -->
          <div v-if="mediaInPost.length > 0" class="mb-4">
            <div class="text-[10px] text-gray-400 uppercase tracking-wide mb-2">In this post ({{ mediaInPost.length }})</div>
            <div class="grid gap-2" style="grid-template-columns: repeat(auto-fill, minmax(90px, 1fr))">
              <div
                v-for="file in mediaInPost"
                :key="file.name"
                class="rounded border border-indigo-200 bg-indigo-50/30 overflow-hidden cursor-pointer hover:border-indigo-400 transition-all"
                title="Click to find in editor"
                @click="findMediaInEditor(file)"
              >
                <div class="aspect-square bg-gray-50 flex items-center justify-center overflow-hidden">
                  <img
                    v-if="/\.(jpg|jpeg|png|gif|svg|webp|avif|ico)$/i.test(file.name)"
                    :src="file.url"
                    :alt="file.name"
                    class="w-full h-full object-cover"
                    loading="lazy"
                  >
                  <div v-else class="i-carbon-document text-2xl text-gray-300"></div>
                </div>
                <div class="px-1.5 py-1">
                  <div class="text-[9px] text-gray-600 truncate">{{ file.name }}</div>
                </div>
              </div>
            </div>
          </div>

          <!-- Available (not referenced) -->
          <div v-if="mediaAvailable.length > 0">
            <div class="text-[10px] text-gray-400 uppercase tracking-wide mb-2">Available ({{ mediaAvailable.length }})</div>
            <div class="grid gap-2" style="grid-template-columns: repeat(auto-fill, minmax(90px, 1fr))">
              <div
                v-for="file in mediaAvailable"
                :key="file.name"
                class="rounded border border-gray-200 overflow-hidden cursor-pointer hover:border-indigo-400 hover:shadow-sm transition-all"
                title="Click to insert"
                @click="insertMediaFromPanel(file)"
              >
                <div class="aspect-square bg-gray-50 flex items-center justify-center overflow-hidden">
                  <img
                    v-if="/\.(jpg|jpeg|png|gif|svg|webp|avif|ico)$/i.test(file.name)"
                    :src="file.url"
                    :alt="file.name"
                    class="w-full h-full object-cover"
                    loading="lazy"
                  >
                  <div v-else class="i-carbon-document text-2xl text-gray-300"></div>
                </div>
                <div class="px-1.5 py-1">
                  <div class="text-[9px] text-gray-600 truncate">{{ file.name }}</div>
                </div>
              </div>
            </div>
          </div>

          <div v-if="!mediaLoading && allMedia.length === 0" class="text-xs text-gray-400 text-center py-8">
            No media uploaded yet.
          </div>

          <!-- Upload button -->
          <div class="mt-4">
            <label class="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs rounded-md border border-gray-300 text-gray-600 bg-white hover:bg-gray-50 cursor-pointer transition-colors">
              <div class="i-carbon-upload text-sm"></div>
              Upload
              <input type="file" class="hidden" multiple accept="image/*,video/*" @change="handleMediaUploadInPanel">
            </label>
          </div>
        </div>
      </div>

      <!-- Block panel (for panel-zone blocks) -->
      <div
        v-if="activePanel && !['preview', 'history', 'media', 'layout'].includes(activePanel) && !diffMode"
        class="w-80 border-l border-gray-200 bg-white flex flex-col shrink-0 overflow-y-auto"
      >
        <div class="px-3 py-1.5 border-b border-gray-100 text-xs text-gray-400 shrink-0">
          {{ getBlockDef(activePanel)?.label }}
        </div>
        <component :is="getBlockComponent(activePanel)" zone="panel" />
      </div>

      <!-- Layout panel -->
      <LayoutPanel
        v-if="activePanel === 'layout' && !diffMode"
        class="w-80 border-l border-gray-200 bg-white shrink-0"
      />

      <!-- History pane -->
      <div
        v-if="showHistory"
        class="w-80 border-l border-gray-200 bg-white flex flex-col shrink-0"
      >
        <div class="px-3 py-1.5 border-b border-gray-100 text-xs text-gray-400 shrink-0">
          Version History
        </div>

        <div v-if="historyLoading" class="flex-1 flex items-center justify-center">
          <span class="text-xs text-gray-400">Loading...</span>
        </div>

        <div v-else-if="historyEntries.length === 0" class="flex-1 flex items-center justify-center p-4">
          <span class="text-xs text-gray-400 text-center">No versions yet. Save some changes first.</span>
        </div>

        <div v-else class="flex-1 overflow-y-auto">
          <button
            v-for="entry in historyEntries"
            :key="entry.full_id"
            class="w-full text-left px-3 py-2 hover:bg-gray-50 cursor-pointer bg-transparent border-none border-b border-gray-100 transition-colors"
            :class="diffVersionId === entry.full_id
              ? 'bg-indigo-50 border-l-2 border-l-indigo-400'
              : 'border-l-2 border-l-transparent'"
            @click="enterDiffMode(entry)"
          >
            <div class="flex items-center gap-1.5">
              <div v-if="diffLoading && diffVersionId === entry.full_id" class="i-carbon-renew text-xs text-indigo-500 animate-spin shrink-0"></div>
              <div class="text-xs text-gray-700 truncate">{{ commitLabel(entry.message) }}</div>
            </div>
            <div class="flex items-center gap-1 mt-0.5 flex-wrap">
              <span class="text-[10px] text-gray-400">{{ formatTimestamp(entry.timestamp) }}</span>
              <span class="text-[10px] text-gray-300 font-mono">{{ entry.id }}</span>
              <span
                v-for="tag in commitTags(entry.message)"
                :key="tag"
                class="px-1 py-0 rounded text-[9px] font-medium"
                :class="tagStyle(tag)"
              >{{ tag }}</span>
            </div>
            <div v-if="entry.note" class="text-[10px] text-gray-500 mt-0.5 italic truncate">{{ entry.note }}</div>
          </button>
        </div>
      </div>
    </div>

    <!-- Media picker modal -->
    <MediaPickerModal
      v-if="showMediaPicker"
      @select="handleMediaSelect"
      @close="showMediaPicker = false"
    />
  </template>
</template>

<style>
.cm-mergeView {
  height: 100%;
}
.cm-mergeView .cm-editor {
  height: 100%;
}
.cm-mergeView .cm-scroller {
  overflow: auto;
}
</style>
