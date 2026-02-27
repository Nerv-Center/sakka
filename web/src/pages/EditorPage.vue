<script setup lang="ts">
import { ref, computed, watch, onMounted, onBeforeUnmount, nextTick } from 'vue'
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
  listSpaces, listCategories, createCategory, listTags, preview as apiPreview,
  getPostHistory, getPostVersion,
  listMedia, uploadMedia,
} from '../api/client'
import type { SpaceInfo, CategoryInfo, TagInfo, VersionEntry, VersionContent, MediaEntry } from '../api/types'
import TagInput from '../components/TagInput.vue'
import MediaPickerModal from '../components/MediaPickerModal.vue'

const route = useRoute()
const router = useRouter()

// --- Route params ---
const paramSpace = route.params.space as string | undefined
const paramCategory = route.params.category as string | undefined
const paramSlug = route.params.slug as string | undefined
const isNew = !paramSlug

// --- Form state ---
const title = ref('')
const selectedSpace = ref(paramSpace ?? '')
const selectedCategory = ref(paramCategory ?? '')
const date = ref(new Date().toISOString().slice(0, 10))
const tags = ref<string[]>([])
const allTags = ref<TagInfo[]>([])
const draft = ref(true)
const summary = ref('')
const series = ref('')
const episode = ref<number | null>(null)
const refs = ref<string[]>([])
const refInput = ref('')
const defaultBody = '#import "sakka.typ": youtube, web-img, accordion, sort-table\n\n'
const body = ref(isNew ? defaultBody : '')

// --- UI state ---
const loading = ref(!isNew)
const saving = ref(false)
const error = ref('')
const saveStatus = ref<'idle' | 'saved' | 'unsaved'>('idle')
const showPreview = ref(false)
const showMetadata = ref(false)
const previewHtml = ref('')
const previewSrcdoc = computed(() =>
  `<!DOCTYPE html><html><head><meta charset="utf-8"><style>body{font-family:system-ui,sans-serif;padding:1.5rem;max-width:none;margin:0;line-height:1.6}img{max-width:100%}</style></head><body>${previewHtml.value}</body></html>`
)
const previewStatus = ref<'idle' | 'compiling' | 'ok' | 'error'>('idle')
const versionNote = ref('')
const showHistory = ref(false)
const historyEntries = ref<VersionEntry[]>([])
const historyLoading = ref(false)
const diffMode = ref(false)
const diffVersionId = ref<string | null>(null)
const diffVersionLabel = ref('')
const diffVersionData = ref<VersionContent | null>(null)
const diffLoading = ref(false)
const restoringVersion = ref(false)
const diffOldLeft = ref(localStorage.getItem('sakka_diff_side') !== 'new-left')
const showPostMedia = ref(false)
const showMediaPicker = ref(false)
const allMedia = ref<MediaEntry[]>([])
const mediaLoading = ref(false)

// --- Dropdown data ---
const allSpaces = ref<SpaceInfo[]>([])
const categories = ref<CategoryInfo[]>([])
const showNewCategory = ref(false)
const newCategoryName = ref('')
const creatingNewCategory = ref(false)

// --- CodeMirror ---
const editorRef = ref<HTMLElement | null>(null)
let editorView: EditorView | null = null
let previewTimer: ReturnType<typeof setTimeout> | null = null
let draftTimer: ReturnType<typeof setTimeout> | null = null
let ready = false

// --- MergeView ---
const mergeRef = ref<HTMLElement | null>(null)
let mergeView: MergeView | null = null

// Track if post has been saved at least once (for edit mode)
const slug = ref(paramSlug ?? '')

const isEditing = computed(() => !!slug.value)

// --- Slug editor state ---
const customSlug = ref('')
const slugManuallyEdited = ref(false)
const slugEditing = ref(false)

function clientSlugify(s: string): string {
  return s.toLowerCase()
    .normalize('NFD').replace(/[\u0300-\u036f]/g, '')
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .replace(/-{2,}/g, '-')
}

const effectiveSlug = computed(() => {
  if (isEditing.value) return slugEditing.value ? customSlug.value : slug.value
  return slugManuallyEdited.value ? customSlug.value : clientSlugify(title.value)
})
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

    if (isNew) {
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
      title.value = post.title
      date.value = post.date
      tags.value = [...post.tags]
      draft.value = post.draft
      summary.value = post.summary ?? ''
      body.value = post.body
      slug.value = paramSlug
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

async function handleCreateCategory() {
  const name = newCategoryName.value.trim()
  if (!name || !selectedSpace.value) return
  creatingNewCategory.value = true
  try {
    const cat = await createCategory(selectedSpace.value, { name })
    categories.value.push(cat)
    selectedCategory.value = cat.slug
    newCategoryName.value = ''
    showNewCategory.value = false
  } catch {
    // silently fail — user can retry
  } finally {
    creatingNewCategory.value = false
  }
}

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
  editorView?.destroy()
  destroyMergeView()
  if (previewTimer) clearTimeout(previewTimer)
  if (draftTimer) clearTimeout(draftTimer)
})

// --- Dirty tracking ---
function markDirty() {
  if (saveStatus.value !== 'unsaved') {
    saveStatus.value = 'unsaved'
  }
  scheduleDraftSave()
}

// Mark dirty on frontmatter changes (ready is set after init to avoid false triggers)
watch([title, selectedSpace, selectedCategory, date, tags, draft, summary, series, episode, refs, customSlug, slugEditing], () => {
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

watch(showPreview, (on) => {
  if (on) {
    showHistory.value = false
    showPostMedia.value = false
    compilePreview()
  }
})

// --- Version History ---
watch(showHistory, (on) => {
  if (on) {
    showPreview.value = false
    loadHistory()
  } else {
    exitDiffMode()
  }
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

function formatTimestamp(iso: string): string {
  const date = new Date(iso)
  const now = Date.now()
  const diff = now - date.getTime()
  const mins = Math.floor(diff / 60000)
  if (mins < 1) return 'Just now'
  if (mins < 60) return `${mins}m ago`
  const hours = Math.floor(mins / 60)
  if (hours < 24) return `${hours}h ago`
  const days = Math.floor(hours / 24)
  if (days < 7) return `${days}d ago`
  return date.toLocaleDateString()
}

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


// --- Refs ---
function addRef() {
  const raw = refInput.value.trim()
  if (raw && !refs.value.includes(raw)) {
    refs.value.push(raw)
  }
  refInput.value = ''
}

function removeRef(index: number) {
  refs.value.splice(index, 1)
}

function handleRefKeydown(e: KeyboardEvent) {
  if (e.key === 'Enter') {
    e.preventDefault()
    addRef()
  } else if (e.key === 'Backspace' && !refInput.value && refs.value.length) {
    refs.value.pop()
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

watch(showPostMedia, async (on) => {
  if (on) {
    showPreview.value = false
    mediaLoading.value = true
    try {
      allMedia.value = await listMedia()
    } catch { /* ignore */ }
    mediaLoading.value = false
  }
})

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
    showPreview.value = !showPreview.value
    return
  }

  if (mod && e.shiftKey && e.key.toLowerCase() === 'h') {
    e.preventDefault()
    if (isEditing.value) showHistory.value = !showHistory.value
    return
  }

  if (mod && !e.shiftKey && e.key.toLowerCase() === 'm') {
    e.preventDefault()
    showMediaPicker.value = !showMediaPicker.value
    return
  }

  if (e.key === 'Escape') {
    if (showMediaPicker.value) { showMediaPicker.value = false; return }
    if (diffMode.value) { exitDiffMode(); return }
    if (showPreview.value) { showPreview.value = false; return }
    if (showHistory.value) { showHistory.value = false; return }
    if (showPostMedia.value) { showPostMedia.value = false; return }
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

      <!-- Location breadcrumb -->
      <div v-if="selectedSpace" class="text-xs text-gray-400 flex items-center gap-1">
        <span class="px-1.5 py-0.5 rounded bg-gray-100 text-gray-600 font-medium">{{ selectedSpace }}</span>
        <span v-if="selectedCategory">/</span>
        <span v-if="selectedCategory" class="px-1.5 py-0.5 rounded bg-gray-100 text-gray-600 font-medium">{{ selectedCategory }}</span>
      </div>

      <div class="flex-1"></div>

      <!-- Save status -->
      <span class="text-xs text-gray-400" v-if="saveStatus === 'saved'">
        <span class="inline-block w-1.5 h-1.5 rounded-full bg-emerald-400 mr-1"></span>Saved
      </span>
      <span class="text-xs text-amber-500" v-else-if="saveStatus === 'unsaved'">
        Unsaved changes
      </span>

      <!-- Version note (edit mode only) -->
      <input
        v-if="isEditing"
        type="text"
        v-model="versionNote"
        placeholder="Version note (optional)"
        class="text-xs px-2 py-1 rounded-md border border-gray-200 bg-white text-gray-600 w-48 outline-none focus:border-indigo-300 placeholder:text-gray-300"
        @keydown.ctrl.s.prevent="save"
        @keydown.meta.s.prevent="save"
      />

      <!-- Draft toggle -->
      <button
        class="text-xs px-2.5 py-1 rounded-full border cursor-pointer transition-colors flex items-center gap-1.5"
        :class="draft
          ? 'border-gray-300 text-gray-500 bg-white hover:bg-gray-50'
          : 'border-emerald-400 text-emerald-600 bg-emerald-50 hover:bg-emerald-100'"
        @click="draft = !draft"
      >
        <span class="inline-block w-1.5 h-1.5 rounded-full" :class="draft ? 'bg-gray-400' : 'bg-emerald-500'"></span>
        {{ draft ? 'Draft' : 'Published' }}
      </button>

      <!-- Preview toggle -->
      <button
        class="text-xs px-2.5 py-1 rounded-md border cursor-pointer transition-colors"
        :class="showPreview
          ? 'border-indigo-300 text-indigo-600 bg-indigo-50'
          : 'border-gray-300 text-gray-500 bg-white hover:bg-gray-50'"
        @click="showPreview = !showPreview"
      >
        Preview
      </button>

      <!-- Post Media toggle -->
      <button
        class="text-xs px-2.5 py-1 rounded-md border cursor-pointer transition-colors flex items-center gap-1"
        :class="showPostMedia
          ? 'border-indigo-300 text-indigo-600 bg-indigo-50'
          : 'border-gray-300 text-gray-500 bg-white hover:bg-gray-50'"
        @click="showPostMedia = !showPostMedia"
      >
        <div class="i-carbon-image text-sm"></div>
        Media
      </button>

      <!-- History toggle (edit mode only) -->
      <button
        v-if="isEditing"
        class="text-xs px-2.5 py-1 rounded-md border cursor-pointer transition-colors flex items-center gap-1"
        :class="showHistory
          ? 'border-indigo-300 text-indigo-600 bg-indigo-50'
          : 'border-gray-300 text-gray-500 bg-white hover:bg-gray-50'"
        @click="showHistory = !showHistory"
      >
        <div class="i-carbon-recently-viewed text-sm"></div>
        History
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

    <!-- Frontmatter -->
    <div class="px-6 py-4 bg-white border-b border-gray-200 shrink-0">
      <!-- Title -->
      <input
        v-model="title"
        type="text"
        placeholder="Post title"
        class="w-full text-2xl font-bold text-gray-900 border-none outline-none bg-transparent p-0 placeholder-gray-300"
      >

      <!-- Slug -->
      <div class="flex items-center gap-2 mt-2">
        <span class="text-xs text-gray-400 shrink-0 w-7">Slug</span>
        <template v-if="!isEditing">
          <input
            v-if="slugManuallyEdited"
            :value="customSlug"
            type="text"
            placeholder="custom-slug"
            class="flex-1 px-2 py-0.5 text-sm font-mono rounded-md border border-indigo-300 bg-white outline-none focus:border-indigo-400"
            @input="customSlug = clientSlugify(($event.target as HTMLInputElement).value)"
          >
          <span
            v-else
            class="flex-1 text-sm font-mono text-gray-400 cursor-pointer hover:text-gray-600 px-2 py-0.5 rounded-md hover:bg-gray-50 transition-colors truncate"
            title="Click to customize slug"
            @click="slugManuallyEdited = true; customSlug = clientSlugify(title)"
          >{{ clientSlugify(title) || 'untitled' }}</span>
          <button
            v-if="slugManuallyEdited"
            class="text-xs text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer p-1 rounded hover:bg-gray-100 transition-colors"
            title="Reset to auto-generated"
            @click="slugManuallyEdited = false; customSlug = ''"
          ><div class="i-carbon-reset text-sm"></div></button>
        </template>
        <template v-else>
          <input
            v-if="slugEditing"
            :value="customSlug"
            type="text"
            class="flex-1 px-2 py-0.5 text-sm font-mono rounded-md border border-amber-300 bg-amber-50 outline-none focus:border-amber-400"
            @input="customSlug = clientSlugify(($event.target as HTMLInputElement).value)"
          >
          <span
            v-else
            class="flex-1 text-sm font-mono text-gray-500 px-2 py-0.5 truncate"
          >{{ slug }}</span>
          <button
            v-if="!slugEditing"
            class="text-xs text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer p-1 rounded hover:bg-gray-100 transition-colors"
            title="Rename slug (changes the URL)"
            @click="slugEditing = true; customSlug = slug"
          ><div class="i-carbon-edit text-sm"></div></button>
          <button
            v-if="slugEditing"
            class="text-xs text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer p-1 rounded hover:bg-gray-100 transition-colors"
            title="Cancel rename"
            @click="slugEditing = false; customSlug = ''"
          ><div class="i-carbon-close text-sm"></div></button>
        </template>
      </div>
      <div v-if="selectedSpace && selectedCategory && effectiveSlug" class="text-xs text-gray-400 mt-0.5 ml-9 font-mono truncate">
        /{{ selectedSpace }}/{{ selectedCategory }}/{{ effectiveSlug }}/
      </div>

      <!-- Location + Date row -->
      <div class="flex items-center gap-2 mt-3 flex-wrap">
        <select
          v-model="selectedSpace"
          :disabled="isEditing"
          class="px-2.5 py-1 text-sm rounded-md border border-gray-300 bg-white outline-none focus:border-indigo-400 disabled:opacity-60 disabled:cursor-not-allowed"
        >
          <option value="">Space...</option>
          <option v-for="sb in allSpaces" :key="sb.slug" :value="sb.slug">{{ sb.name }}</option>
        </select>
        <span class="text-gray-400 text-sm">/</span>
        <select
          v-model="selectedCategory"
          :disabled="isEditing || !selectedSpace"
          class="px-2.5 py-1 text-sm rounded-md border border-gray-300 bg-white outline-none focus:border-indigo-400 disabled:opacity-60 disabled:cursor-not-allowed"
        >
          <option value="">Category...</option>
          <option v-for="cat in categories" :key="cat.slug" :value="cat.slug">{{ cat.name }}</option>
        </select>

        <!-- Inline new category -->
        <template v-if="!isEditing && selectedSpace">
          <template v-if="showNewCategory">
            <input
              v-model="newCategoryName"
              type="text"
              placeholder="Name..."
              class="px-2 py-1 text-sm rounded-md border border-gray-300 bg-white outline-none focus:border-indigo-400 w-28"
              @keydown.enter="handleCreateCategory"
              @keydown.escape="showNewCategory = false"
            >
            <button
              class="px-2 py-1 text-xs rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors disabled:opacity-50 border-none cursor-pointer"
              :disabled="!newCategoryName.trim() || creatingNewCategory"
              @click="handleCreateCategory"
            >
              {{ creatingNewCategory ? '...' : 'Add' }}
            </button>
          </template>
          <button
            v-else
            class="p-1 text-gray-400 hover:text-indigo-500 bg-transparent border-none cursor-pointer rounded hover:bg-gray-100 transition-colors"
            title="New category"
            @click="showNewCategory = true"
          >
            <div class="i-carbon-add text-sm"></div>
          </button>
        </template>

        <div class="ml-auto">
          <input
            v-model="date"
            type="text"
            placeholder="YYYY-MM-DD"
            pattern="\d{4}-\d{2}-\d{2}"
            class="px-2.5 py-1 text-sm rounded-md border border-gray-300 bg-white outline-none focus:border-indigo-400 font-mono w-28"
          >
        </div>
      </div>

      <!-- Tags -->
      <div class="mt-3">
        <TagInput v-model="tags" :all-tags="allTags" />
      </div>

      <!-- Collapsible metadata -->
      <div class="mt-3">
        <button
          class="text-xs text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer flex items-center gap-1 p-0"
          @click="showMetadata = !showMetadata"
        >
          <div class="i-carbon-chevron-right text-[10px] transition-transform" :class="showMetadata ? 'rotate-90' : ''"></div>
          Metadata
          <span v-if="summary || series || refs.length" class="ml-1 w-4 h-4 rounded-full bg-gray-200 text-gray-500 text-[10px] inline-flex items-center justify-center">
            {{ [summary ? 1 : 0, series ? 1 : 0, refs.length ? 1 : 0].reduce((a, b) => a + b, 0) }}
          </span>
        </button>

        <div v-if="showMetadata" class="mt-2 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 items-center">
          <!-- Summary -->
          <label class="text-xs text-gray-400 select-none">Summary</label>
          <input
            v-model="summary"
            type="text"
            placeholder="One-line summary..."
            class="w-full px-2 py-1 text-sm rounded bg-transparent border border-transparent outline-none hover:border-gray-200 focus:border-indigo-400 focus:bg-white transition-colors"
          >

          <!-- Series + Episode -->
          <label class="text-xs text-gray-400 select-none">Series</label>
          <div class="flex items-center gap-2">
            <input
              v-model="series"
              type="text"
              placeholder="series-slug"
              class="flex-1 px-2 py-1 text-sm font-mono rounded bg-transparent border border-transparent outline-none hover:border-gray-200 focus:border-indigo-400 focus:bg-white transition-colors"
            >
            <span class="text-xs text-gray-300">#</span>
            <input
              v-model.number="episode"
              type="number"
              min="1"
              placeholder="—"
              class="w-14 px-2 py-1 text-sm rounded bg-transparent border border-transparent outline-none hover:border-gray-200 focus:border-indigo-400 focus:bg-white transition-colors text-center"
            >
          </div>

          <!-- Refs -->
          <label class="text-xs text-gray-400 select-none self-start mt-1">Refs</label>
          <div class="flex items-center flex-wrap gap-1.5 py-0.5">
            <span
              v-for="(r, i) in refs"
              :key="r"
              class="inline-flex items-center gap-1 px-2 py-0.5 rounded text-xs bg-gray-100 text-gray-600 font-mono"
            >
              {{ r }}
              <button
                class="text-gray-400 hover:text-gray-700 bg-transparent border-none cursor-pointer p-0 text-xs leading-none"
                @click="removeRef(i)"
              >&times;</button>
            </span>
            <input
              v-model="refInput"
              type="text"
              placeholder="add ref..."
              class="border-none outline-none bg-transparent text-sm text-gray-700 placeholder-gray-300 w-24 py-0.5 font-mono"
              @keydown="handleRefKeydown"
              @blur="addRef"
            >
          </div>
        </div>
      </div>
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
