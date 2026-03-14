<script setup lang="ts">
import { ref, shallowRef, computed, watch, onMounted, onBeforeUnmount, nextTick, type Component } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { EditorState } from '@codemirror/state'
import { EditorView, keymap, lineNumbers } from '@codemirror/view'
import { defaultKeymap, history, historyKeymap } from '@codemirror/commands'
import { closeBrackets, closeBracketsKeymap } from '@codemirror/autocomplete'
import { bracketMatching } from '@codemirror/language'
import { oneDark } from '@codemirror/theme-one-dark'
import { markdown } from '@codemirror/lang-markdown'
import { MergeView } from '@codemirror/merge'
import { gutterDiffExtension, setBaseline } from '../editor/gutterDiff'
import { typstLanguage } from '../editor/typstHighlight'
import { typstAutocomplete, setLibCompletions } from '../editor/typstAutocomplete'
import { lintGutter } from '@codemirror/lint'
import { typstLspExtension } from '../editor/lspClient'
import {
  getPost, createPost, updatePost, deletePost,
  listSpaces, listCategories, listTags, listLibModules, preview as apiPreview,
  getPostHistory, getPostVersion,
  listMedia, uploadMedia, getSettings,
} from '../api/client'
import { classifyMedia } from '../utils/mediaTypes'
import type { VersionEntry, VersionContent, MediaEntry } from '../api/types'
import MediaPickerModal from '../components/MediaPickerModal.vue'
import EditorToolbar from '../components/editor/EditorToolbar.vue'
import InsertToolbar from '../components/editor/InsertToolbar.vue'
import HistoryPanel from '../components/editor/HistoryPanel.vue'
import DiffBanner from '../components/editor/DiffBanner.vue'
import PostMediaPanel from '../components/editor/PostMediaPanel.vue'
import LayoutPanel from '../components/editor/LayoutPanel.vue'
import { useLocale } from '../composables/useLocale'
import { useEditorState } from '../composables/useEditorState'
import { useEditorLayout } from '../composables/useEditorLayout'
import { useFormSnapshot } from '../composables/useFormSnapshot'
import { EDITOR_BLOCKS } from '../editor/blocks'

const { formatRelative } = useLocale()

// --- Editor state (shared with blocks) ---
const es = useEditorState()
const {
  title, summary, tags, selectedSpace, selectedCategory,
  customSlug, slugManuallyEdited, slugEditing, slug, date,
  draft, body, versionNote, publishAt, visibility, sticky, license, cover,
  allSpaces, categories, allTags,
  isNew, isEditing, effectiveSlug, postStatus, init: initState, loadPost, reset: resetState,
} = es

// --- Dirty tracking (snapshot-based) ---
const { isDirty, takeSnapshot } = useFormSnapshot(() => [
  title.value, body.value, tags.value, summary.value,
  draft.value, date.value, publishAt.value, visibility.value,
  sticky.value, customSlug.value, license.value, cover.value,
  selectedSpace.value, selectedCategory.value,
])

// --- Block layout ---
const { headerBlocks, panelBlocks, layoutEditMode, reorderBlock } = useEditorLayout()

function getBlockComponent(key: string): Component | undefined {
  return EDITOR_BLOCKS.find(b => b.key === key)?.component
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
const defaultBody = '#import "sakka.typ": youtube, media, accordion, sort-table\n\n'
if (isNew.value) body.value = defaultBody

// --- UI state ---
const loading = ref(!isNew.value)
const saving = ref(false)
const error = ref('')
const saveStatus = ref<'idle' | 'saved'>('idle')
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
const editorView = shallowRef<EditorView | null>(null)
let previewTimer: ReturnType<typeof setTimeout> | null = null
let draftTimer: ReturnType<typeof setTimeout> | null = null
let ready = false
let lspEnabled = false
let projectRootUri = ''

// --- MergeView ---
const mergeRef = ref<HTMLElement | null>(null)
let mergeView: MergeView | null = null

const canSave = computed(() =>
  title.value.trim() !== '' &&
  selectedSpace.value !== '' &&
  selectedCategory.value !== '' &&
  effectiveSlug.value !== '' &&
  !saving.value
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

function persistDraft() {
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

function scheduleAutosave() {
  if (draftTimer) clearTimeout(draftTimer)
  draftTimer = setTimeout(persistDraft, 2000)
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

  if (editorView.value) {
    editorView.value.dispatch({
      changes: { from: 0, to: editorView.value.state.doc.length, insert: data.body },
    })
  }

  pendingDraft.value = null
}

function discardDraft() {
  pendingDraft.value = null
  localStorage.removeItem(draftKey())
}

// --- Load spaces + categories ---
onMounted(async () => {
  // Non-blocking: fetch tags and lib modules for autocomplete
  listTags().then(t => { allTags.value = t }).catch(() => {})
  listLibModules().then(mods => { setLibCompletions(mods) }).catch(() => {})

  // Fetch editor settings in parallel with the rest of the data loading so
  // we know whether to add the LSP extension before initEditor() is called
  const settingsPromise = getSettings().catch(() => null)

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
      takeSnapshot()
    }

    // Check for a saved draft in localStorage (may make isDirty true)
    loadDraft()

    // Snapshot for new posts (after draft restore so isDirty starts clean)
    if (isNew.value) takeSnapshot()
  } catch (e: any) {
    error.value = e.message || 'Failed to load'
  } finally {
    const settings = await settingsPromise
    lspEnabled = settings?.config.editor?.tinymist_lsp ?? false
    projectRootUri = settings?.project_root_uri ?? ''
    loading.value = false
    await nextTick()
    await initEditor()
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
async function initEditor() {
  if (!editorRef.value || editorView.value) return

  const lspExt = lspEnabled && paramSpace && paramCategory && paramSlug
    ? [lintGutter(), await typstLspExtension(projectRootUri, paramSpace, paramCategory, paramSlug)]
    : [typstAutocomplete()]

  const state = EditorState.create({
    doc: body.value,
    extensions: [
      lineNumbers(),
      history(),
      keymap.of([
        { key: 'Mod-s', run: () => { if (!isEditing.value || isDirty.value) { if (postStatus.value === 'draft') saveDraft(); else updatePublished() } return true }, preventDefault: true },
        ...defaultKeymap,
        ...historyKeymap,
      ]),
      ...typstLanguage(),
      bracketMatching(),
      closeBrackets(),
      keymap.of(closeBracketsKeymap),
      ...lspExt,
      oneDark,
      EditorView.updateListener.of((update) => {
        if (update.docChanged) {
          body.value = update.state.doc.toString()
          scheduleAutosave()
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

  editorView.value = new EditorView({
    state,
    parent: editorRef.value,
  })
  es.editorView.value = editorView.value
}

onBeforeUnmount(() => {
  window.removeEventListener('keydown', handleKeydown)
  layoutEditMode.value = false
  editorView.value?.destroy()
  es.editorView.value = null
  destroyMergeView()
  if (previewTimer) clearTimeout(previewTimer)
  if (draftTimer) clearTimeout(draftTimer)
  resetState()
})

// Autosave on frontmatter changes (ready is set after init to avoid false triggers)
watch([title, selectedSpace, selectedCategory, date, tags, draft, summary, customSlug, slugEditing, publishAt, visibility, sticky, license, cover], () => {
  if (ready) scheduleAutosave()
})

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

// formatTimestamp → useLocale().formatRelative
const formatTimestamp = formatRelative

function commitLabel(message: string): string {
  if (!message) return 'Untitled change'
  const colon = message.indexOf(':')
  return colon > 0 ? message.slice(0, colon).trim() : message
}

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

    if (editorView.value) {
      editorView.value.dispatch({
        changes: { from: 0, to: editorView.value.state.doc.length, insert: diffVersionData.value.body },
      })
    }

    exitDiffMode()
  } catch (e: any) {
    error.value = e.message || 'Restore failed'
  } finally {
    restoringVersion.value = false
  }
}

const diffCanGoNewer = computed(() => {
  if (!diffVersionId.value || !historyEntries.value.length) return false
  return historyEntries.value.findIndex(e => e.full_id === diffVersionId.value) > 0
})

const diffCanGoOlder = computed(() => {
  if (!diffVersionId.value || !historyEntries.value.length) return false
  return historyEntries.value.findIndex(e => e.full_id === diffVersionId.value) < historyEntries.value.length - 1
})

// --- Media panel helpers ---

function insertSnippet(snippet: string) {
  if (!editorView.value) return
  const { from, to } = editorView.value.state.selection.main
  editorView.value.dispatch({
    changes: { from, to, insert: snippet },
    selection: { anchor: from + snippet.length },
  })
  editorView.value.focus()
}

function handleMediaSelect(url: string) {
  insertSnippet(`#media("${url}")`)
  showMediaPicker.value = false
}

function handleMediaInsert(url: string) {
  insertSnippet(`#media("${url}")`)
}

function handleMediaFind(media: MediaEntry) {
  if (!editorView.value) return
  const doc = editorView.value.state.doc.toString()
  const urlIdx = doc.indexOf(media.url)
  const idx = urlIdx !== -1 ? urlIdx : doc.indexOf(media.name)
  if (idx === -1) return
  const len = urlIdx !== -1 ? media.url.length : media.name.length
  editorView.value.dispatch({
    selection: { anchor: idx, head: idx + len },
    scrollIntoView: true,
  })
  editorView.value.focus()
}

async function loadMediaPanel() {
  mediaLoading.value = true
  try {
    allMedia.value = await listMedia()
  } catch { /* ignore */ }
  mediaLoading.value = false
}

function handleMediaChanged() {
  listMedia().then(m => { allMedia.value = m }).catch(() => {})
}

// --- Drag-and-drop media upload ---
const draggingFile = ref(false)
let dragCounter = 0

function onEditorDragEnter(e: DragEvent) {
  e.preventDefault()
  if (!e.dataTransfer?.types.includes('Files')) return
  dragCounter++
  draggingFile.value = true
}

function onEditorDragLeave(e: DragEvent) {
  e.preventDefault()
  dragCounter--
  if (dragCounter <= 0) {
    dragCounter = 0
    draggingFile.value = false
  }
}

function onEditorDragOver(e: DragEvent) {
  e.preventDefault()
}

async function onEditorDrop(e: DragEvent) {
  e.preventDefault()
  dragCounter = 0
  draggingFile.value = false

  const files = e.dataTransfer?.files
  if (!files?.length || !editorView.value) return

  // Determine cursor position from drop coordinates
  const pos = editorView.value.posAtCoords({ x: e.clientX, y: e.clientY })
  const insertAt = pos ?? editorView.value.state.selection.main.from

  try {
    const entries = await uploadMedia(files, selectedSpace.value || undefined)
    const snippets = entries.map(entry => {
      const cat = classifyMedia(entry.name)
      if (cat === 'image' || cat === 'video') return `#media("${entry.url}")`
      return `#link("${entry.url}")[${entry.name}]`
    })
    const text = snippets.join('\n')
    editorView.value.dispatch({
      changes: { from: insertAt, insert: text },
      selection: { anchor: insertAt + text.length },
    })
    editorView.value.focus()
    handleMediaChanged()
  } catch { /* upload errors handled by the API layer */ }
}

// --- Save ---
const hasScheduledDate = computed(() => {
  if (!publishAt.value) return false
  const dt = new Date(publishAt.value)
  return !isNaN(dt.getTime()) && dt > new Date()
})

/** Core save logic shared by all save actions. */
async function doSave() {
  if (!canSave.value) return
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
        date: date.value,
        publish_at: publishAt.value ?? '',
        visibility: visibility.value,
        sticky: sticky.value,
        license: license.value ?? undefined,
        cover: cover.value ?? undefined,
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
        publish_at: publishAt.value ?? undefined,
        visibility: visibility.value,
        sticky: sticky.value,
        license: license.value ?? undefined,
        cover: cover.value ?? undefined,
      })
      // Post created — switch to edit mode
      slug.value = result.slug
      slugManuallyEdited.value = false
      customSlug.value = ''
      router.replace(`/editor/${selectedSpace.value}/${selectedCategory.value}/${result.slug}`)
    }
    saveStatus.value = 'saved'
    versionNote.value = ''
    takeSnapshot()

    // Clear autosave draft and update server hash
    currentServerHash = simpleHash(title.value + '\0' + body.value)
    localStorage.removeItem(draftKey())
    localStorage.removeItem('sakka:draft:new')

    // Update diff baseline to current (just-saved) content
    if (editorView.value) {
      editorView.value.dispatch({ effects: setBaseline.of(editorView.value.state.doc.toString()) })
    }

    // Refresh history if panel is open
    if (showHistory.value) loadHistory()
  } catch (e: any) {
    error.value = e.message || 'Save failed'
  } finally {
    saving.value = false
  }
}

function saveDraft() {
  draft.value = true
  publishAt.value = null
  doSave()
}

function publish() {
  draft.value = false
  publishAt.value = null
  doSave()
}

function schedule() {
  draft.value = false
  // Keep publishAt as-is
  doSave()
}

function updatePublished() {
  // Keep current state
  doSave()
}

// --- Keyboard shortcuts ---
function handleKeydown(e: KeyboardEvent) {
  const mod = e.ctrlKey || e.metaKey

  if (mod && !e.shiftKey && e.key === 's') {
    e.preventDefault()
    if (isEditing.value && !isDirty.value) return
    if (postStatus.value === 'draft') saveDraft()
    else updatePublished()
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
    <EditorToolbar
      :save-status="saveStatus"
      :is-dirty="isDirty"
      :saving="saving"
      :can-save="canSave"
      :is-editing="isEditing"
      :active-panel="activePanel"
      :post-status="postStatus"
      :has-scheduled-date="hasScheduledDate"
      @go-back="router.push('/posts')"
      @toggle-panel="togglePanel"
      @toggle-layout="toggleLayoutMode"
      @delete="handleDelete"
      @save-draft="saveDraft"
      @publish="publish"
      @schedule="schedule"
      @update="updatePublished"
    />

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
    <InsertToolbar :editor-view="editorView" @open-media-picker="showMediaPicker = true" />

    <!-- Editor + Panels -->
    <div class="flex-1 flex overflow-hidden">
      <!-- Normal editor (hidden in diff mode, preserved) -->
      <div
        class="flex-1 overflow-hidden relative"
        v-show="!diffMode"
        @dragenter="onEditorDragEnter"
        @dragleave="onEditorDragLeave"
        @dragover="onEditorDragOver"
        @drop="onEditorDrop"
      >
        <div ref="editorRef" class="w-full h-full"></div>
        <div
          v-if="draggingFile"
          class="absolute inset-0 bg-indigo-500/10 border-2 border-dashed border-indigo-400 rounded-lg flex items-center justify-center z-10 pointer-events-none"
        >
          <span class="text-indigo-600 font-medium text-sm bg-white/90 px-4 py-2 rounded-lg shadow-sm">
            Drop to upload &amp; insert
          </span>
        </div>
      </div>

      <!-- Diff view -->
      <DiffBanner
        v-if="diffMode"
        :version-label="diffVersionLabel"
        :can-go-newer="diffCanGoNewer"
        :can-go-older="diffCanGoOlder"
        :restoring="restoringVersion"
        :swapped="!diffOldLeft"
        @navigate="navigateDiffVersion"
        @restore="handleRestore"
        @swap="toggleDiffSide"
        @close="exitDiffMode"
      >
        <div ref="mergeRef" class="flex-1 overflow-hidden"></div>
      </DiffBanner>

      <!-- Preview pane (hidden in diff mode) -->
      <div
        v-if="showPreview && !diffMode"
        class="w-1/2 border-l border-gray-200 bg-white flex flex-col"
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
        ></iframe>
      </div>

      <!-- Post Media pane -->
      <PostMediaPanel
        v-if="showPostMedia && !diffMode"
        :body="body"
        :media-items="allMedia"
        :loading="mediaLoading"
        @insert="handleMediaInsert"
        @find="handleMediaFind"
        @media-changed="handleMediaChanged"
      />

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
      <HistoryPanel
        v-if="showHistory"
        :entries="historyEntries"
        :loading="historyLoading"
        :active-version-id="diffVersionId"
        :diff-loading="diffLoading"
        @enter-diff="enterDiffMode"
      />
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

/* LSP hover tooltip from tinymist (rendered as HTML via marked) */
.cm-tooltip.documentation {
  max-width: 420px;
  max-height: 280px;
  overflow-y: auto;
  padding: 8px 12px;
  font-size: 13px;
  line-height: 1.6;
  font-family: ui-sans-serif, system-ui, sans-serif;
  background: #1e1e2e;
  color: #cdd6f4;
  border: 1px solid #45475a;
  border-radius: 6px;
  box-shadow: 0 4px 12px rgba(0, 0, 0, 0.4);
}
.cm-tooltip.documentation p { margin: 0 0 6px; }
.cm-tooltip.documentation p:last-child { margin-bottom: 0; }
.cm-tooltip.documentation code {
  font-family: ui-monospace, 'SF Mono', monospace;
  font-size: 12px;
  background: rgba(255, 255, 255, 0.08);
  padding: 1px 5px;
  border-radius: 3px;
}
.cm-tooltip.documentation pre {
  margin: 4px 0;
  padding: 6px 8px;
  background: rgba(0, 0, 0, 0.3);
  border-radius: 4px;
  overflow-x: auto;
}
.cm-tooltip.documentation pre code {
  background: transparent;
  padding: 0;
}
</style>
