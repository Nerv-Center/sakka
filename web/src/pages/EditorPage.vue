<script setup lang="ts">
import { ref, computed, watch, onMounted, onBeforeUnmount, nextTick, type Component } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  getPost, listSpaces, listCategories, listTags,
  getPostHistory, getSettings, getThemeFile,
} from '@/api/client'
import type { VersionEntry } from '@/api/types'
import { toErrorMessage } from '@/utils/error'
import BaseModal from '@/components/ui/BaseModal.vue'
import MediaBrowser from '@/components/editor/MediaBrowser.vue'
import EditorToolbar from '@/components/editor/EditorToolbar.vue'
import InsertToolbar from '@/components/editor/InsertToolbar.vue'
import DiffBanner from '@/components/editor/DiffBanner.vue'
import EditorStatusBar from '@/components/editor/EditorStatusBar.vue'
import EditorSidebar from '@/components/editor/EditorSidebar.vue'
import EditorDialog from '@/components/ui/EditorDialog.vue'
import PublishingBlock from '@/components/editor/PublishingBlock.vue'
import LicenseBlock from '@/components/editor/LicenseBlock.vue'
import CoverBlock from '@/components/editor/CoverBlock.vue'
import EditorSettingsDialog from '@/components/editor/EditorSettingsDialog.vue'
import { useLocale } from '@/composables/useLocale'
import { useEditorState } from '@/composables/useEditorState'
import { useEditorLayout } from '@/composables/useEditorLayout'
import { useFormSnapshot } from '@/composables/useFormSnapshot'
import { useEditorPreview } from '@/composables/useEditorPreview'
import { useDraftAutosave } from '@/composables/useDraftAutosave'
import { useDiffMode } from '@/composables/useDiffMode'
import { useMediaDragDrop } from '@/composables/useMediaDragDrop'
import { useCodemirror } from '@/composables/useCodemirror'
import { useEditorSave } from '@/composables/useEditorSave'
import { useEditorKeybindings } from '@/composables/useEditorKeybindings'
import { useEditorMedia } from '@/composables/useEditorMedia'
import { useResizableSplit } from '@/composables/useResizableSplit'
import { STORAGE_KEYS } from '@/utils/storage-keys'
import { EDITOR_BLOCKS } from '@/editor/blocks'
import { parseMediaCall, replaceMediaOnLine, type MediaParams } from '@/editor/mediaParams'
import { ensureSakkaImport } from '@/editor/ensureImport'
import ImageEditPanel from '@/components/editor/ImageEditPanel.vue'
import ImageEditPopover from '@/components/editor/ImageEditPopover.vue'
import PreviewPane from '@/components/editor/PreviewPane.vue'
import LeftAppRail from '@/components/editor/LeftAppRail.vue'
import TopBar from '@/components/editor/TopBar.vue'
import ManuscriptHead from '@/components/editor/ManuscriptHead.vue'
import EditorTabStrip from '@/components/editor/EditorTabStrip.vue'
import EditorTab from '@/components/editor/EditorTab.vue'
import { useEditorTabs } from '@/composables/useEditorTabs'
import AttachmentsTab from '@/components/editor/AttachmentsTab.vue'
import SettingsTab from '@/components/editor/SettingsTab.vue'
import { TYPST_INSERTIONS } from '@/editor/typstInsertions'

const { formatRelative } = useLocale()

// --- Editor state (shared with blocks) ---
const es = useEditorState()
const {
  postId,
  title, summary, tags, selectedSpace, selectedCategory,
  customSlug, slugManuallyEdited, slugEditing, slug, date,
  draft, body, versionNote, publishAt, visibility, sticky, parent, license, cover,
  allSpaces, categories, allTags,
  isNew, isEditing, effectiveSlug, postStatus, init: initState, loadPost, reset: resetState,
} = es

// --- Dirty tracking (snapshot-based) ---
const { isDirty, takeSnapshot } = useFormSnapshot(() => [
  title.value, body.value, tags.value, summary.value,
  draft.value, date.value, publishAt.value, visibility.value,
  sticky.value, parent.value, customSlug.value, license.value, cover.value,
  selectedSpace.value, selectedCategory.value,
])

// --- Block layout ---
const {
  headerBlocks, panelBlocks, layoutEditMode,
  handleHeaderDragStart, handleHeaderDragOver, handleHeaderDrop, handleHeaderDragEnd,
} = useEditorLayout()

function getBlockComponent(key: string): Component | undefined {
  return EDITOR_BLOCKS.find(b => b.key === key)?.component
}
function getBlockDef(key: string) {
  return EDITOR_BLOCKS.find(b => b.key === key)
}

const route = useRoute()
const router = useRouter()

// --- Back navigation ---
// Returns to the user's bundle landing instead of a hardcoded /posts —
// editors land back in editor bundle, admins in admin bundle.
import { useAuth as _useAuthForBack } from '@/composables/useAuth'
import { bundleLandingPath as _bundleLandingPath } from '@/bundles'
const _auth = _useAuthForBack()
const backTarget = computed(() => {
  const b = _auth.user.value?.default_bundle
  return b ? _bundleLandingPath(b) : '/admin/posts'
})
function goBack() {
  router.push(backTarget.value)
}

// --- Phase 3 scaffolding state ---
const { activeTab, setTab } = useEditorTabs(route as any, router)
const editorTabRef = ref<InstanceType<typeof EditorTab> | null>(null)
const showRightRail = ref(false)
const avatarMenuOpen = ref(false)

const userInitial = computed(() => {
  const u = (_auth.user.value?.username ?? 'U') as string
  return u[0]?.toUpperCase() ?? 'U'
})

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
const error = ref('')
const showPreview = ref(localStorage.getItem(STORAGE_KEYS.EDITOR_PREVIEW) === '1')
const showSidebar = ref(localStorage.getItem(STORAGE_KEYS.EDITOR_SIDEBAR) === '1')
const showMetadata = ref(localStorage.getItem(STORAGE_KEYS.EDITOR_METADATA) !== '0') // visible by default
const previewLayout = ref<'split' | 'tab'>(
  (localStorage.getItem(STORAGE_KEYS.EDITOR_PREVIEW_LAYOUT) as 'split' | 'tab') || 'split'
)
const previewTabActive = ref<'editor' | 'preview'>('editor')
// Legacy compat: activePanel still used by keybindings/layout — will be removed in top bar refactor
const activePanel = ref<string | null>(null)

// --- Toolbar ref (for floating sidebar CSS var) ---
const toolbarRef = ref<HTMLElement | null>(null)

// --- Theme CSS for preview ---
const previewThemeCss = ref('')

// --- Preview mode ---
type PreviewMode = 'browse' | 'pan' | 'block'
const previewMode = ref<PreviewMode>('browse')
const editingImage = ref<{
  line: number
  params: import('@/editor/mediaParams').MediaParams
  /** Click position for floating popover (focus/tab mode) */
  top?: number
  left?: number
} | null>(null)

const imageEditorIsDocked = computed(() =>
  !focusMode.value && previewLayout.value === 'split'
)

function cyclePreviewMode() {
  const modes: PreviewMode[] = ['browse', 'pan', 'block']
  const idx = modes.indexOf(previewMode.value)
  previewMode.value = modes[(idx + 1) % modes.length]
}

function setPreviewMode(m: PreviewMode) {
  if (previewMode.value === m) previewMode.value = 'browse'
  else previewMode.value = m
  if (previewMode.value !== 'block') closeImageEditor()
}

const {
  previewHtml, previewBlocks, previewStatus,
  schedulePreview, compilePreview,
  clearCache: clearPreviewCache,
  clearAllCaches: clearAllPreviewCaches,
  loadPersistentCache: loadPreviewCache,
  cleanup: cleanupPreview,
} = useEditorPreview(
  body, showPreview,
  paramSpace && paramCategory && paramSlug ? `${paramSpace}/${paramCategory}/${paramSlug}` : undefined,
)

const historyEntries = ref<VersionEntry[]>([])
const historyLoading = ref(false)

const {
  diffMode, diffVersionId, diffVersionLabel, diffLoading,
  restoringVersion, diffOldLeft, mergeRef,
  diffCanGoNewer, diffCanGoOlder,
  enterDiffMode, exitDiffMode, toggleDiffSide, navigateDiffVersion, handleRestore,
  destroyMergeView,
} = useDiffMode({
  body, slug, selectedSpace, selectedCategory, error, title,
  editorView: es.editorView,
  historyEntries,
  formatTimestamp: formatRelative,
})

const draftAutosave = useDraftAutosave({
  title, body, tags, summary, draft, slug,
  selectedSpace, selectedCategory, isNew,
  editorView: es.editorView,
})
const { pendingDraft, scheduleAutosave } = draftAutosave

// --- CodeMirror ---
const { editorRef, editorView, cursorPos, wordWrap, fontSize, init: initCM, resetBaseline, destroy: destroyCM } = useCodemirror({
  body,
  onDocChanged() {
    scheduleAutosave()
    schedulePreview()
  },
  onSave() {
    if (!isEditing.value || isDirty.value) {
      if (postStatus.value === 'draft') saveDraft()
      else updatePublished()
    }
    return true
  },
  onSelectionChange(hasSelection, from, _to) {
    if (hasSelection) {
      const view = editorView.value
      if (!view) return
      const coords = view.coordsAtPos(from)
      if (!coords) return
      editorTabRef.value?.showSelectionBar(coords.top, coords.left)
    } else {
      editorTabRef.value?.hideSelectionBar()
    }
  },
  onTextChange(_cursorPos, lineTextUpToCursor) {
    if (/^\/\w*$/.test(lineTextUpToCursor)) {
      const view = editorView.value
      if (!view) return
      const coords = view.coordsAtPos(_cursorPos)
      if (!coords) return
      const query = lineTextUpToCursor.slice(1) // strip the leading '/'
      editorTabRef.value?.showSlash(coords.bottom + 4, coords.left, query)
    } else {
      editorTabRef.value?.hideSlash()
    }
  },
})

// Sync editorView into shared state
watch(editorView, (v) => { es.editorView.value = v })

// --- Media ---
const {
  showMediaPicker, allMedia, mediaLoading,
  handleMediaSelect, handleMediaInsert, handleMediaFind, handleMediaChanged, loadMediaPanel,
} = useEditorMedia({ editorView })

// Media picker mode: 'single' for normal insert, 'carousel' or 'compare' for multi-select
const mediaPickerMode = ref<'single' | 'carousel' | 'compare'>('single')

function openMediaPicker(mode: 'single' | 'carousel' | 'compare' = 'single') {
  mediaPickerMode.value = mode
  showMediaPicker.value = true
  // Load media if not already loaded
  loadMediaPanel()
}

function handleMultiMediaSelect(urls: string[], options?: { fit?: string }) {
  showMediaPicker.value = false
  const view = editorView.value
  if (!view || urls.length < 2) return

  const filenames = urls.map(u => {
    if (u.startsWith('/media/')) return u.slice(7)
    if (u.startsWith('media/')) return u.slice(6)
    return u
  })

  let snippet: string
  if (mediaPickerMode.value === 'carousel') {
    const slides = filenames.map(f => `  media("${f}"),`).join('\n')
    const fitParam = options?.fit && options.fit !== 'cover' ? `  fit: "${options.fit}",\n` : ''
    snippet = `#carousel(\n${fitParam}${slides}\n)\n`
  } else {
    snippet = `#compare("${filenames[0]}", "${filenames[1]}")\n`
  }

  // Ensure imports
  ensureSakkaImport(view, mediaPickerMode.value === 'carousel' ? 'carousel' : 'compare')
  if (mediaPickerMode.value === 'carousel') ensureSakkaImport(view, 'media')

  // Insert before the current line (carousel/compare goes above the cursor position)
  const cursor = view.state.selection.main.head
  const line = view.state.doc.lineAt(cursor)
  const insertAt = line.from

  view.dispatch({
    changes: { from: insertAt, insert: snippet + '\n' },
    selection: { anchor: insertAt + snippet.length },
  })
  view.focus()
}

const {
  draggingFile,
  onEditorDragEnter, onEditorDragLeave, onEditorDragOver, onEditorDrop,
} = useMediaDragDrop(editorView, selectedSpace, handleMediaChanged, handleImportFile)

// --- Save ---
const {
  saving, saveStatus, lastSavedAt, canSave, hasScheduledDate,
  saveDraft, publish, schedule, updatePublished, handleDelete,
} = useEditorSave({
  title, summary, tags, body, draft, date, versionNote,
  publishAt, visibility, sticky, parent, license, cover,
  slug, customSlug, slugEditing, slugManuallyEdited,
  selectedSpace, selectedCategory, effectiveSlug,
  isEditing, postStatus, error,
  takeSnapshot, resetBaseline,
  draftAutosave: {
    cancelPending: draftAutosave.cancelPending,
    draftKey: draftAutosave.draftKey,
    setServerHash: draftAutosave.setServerHash,
    clearDraft: draftAutosave.clearDraft,
  },
  reloadHistory() { if (showSidebar.value) loadHistory() },
})

// --- Image editor ---
function handleImageClick(line: number) {
  const view = editorView.value
  if (!view) return

  const docLine = view.state.doc.line(line)
  const params = parseMediaCall(docLine.text)
  if (!params) return

  editingImage.value = { line, params }
}

function handleImageUpdate(params: MediaParams) {
  if (!editingImage.value || !editorView.value) return

  const line = editingImage.value.line
  const docLine = editorView.value.state.doc.line(line)
  const newText = replaceMediaOnLine(docLine.text, params)

  editorView.value.dispatch({
    changes: { from: docLine.from, to: docLine.to, insert: newText },
  })

  editingImage.value = { ...editingImage.value, params }
}

function closeImageEditor() {
  editingImage.value = null
}

function handleBlockDrag(fromIndex: number, toIndex: number, position: 'before' | 'after') {
  const view = editorView.value
  const blocks = previewBlocks.value
  if (!view || !blocks.length) return

  const fromBlock = blocks[fromIndex]
  const toBlock = blocks[toIndex]
  if (!fromBlock || !toBlock || fromIndex === toIndex) return


  const doc = view.state.doc
  const lines = doc.toString().split('\n')

  // Extract the block lines (0-based indices)
  const fromStart = fromBlock.startLine - 1
  const fromEnd = fromBlock.endLine - 1
  const blockLines = lines.slice(fromStart, fromEnd + 1)

  // Include trailing blank line if it exists (visual spacing)
  const hasTrailingBlank = fromEnd + 1 < lines.length && lines[fromEnd + 1].trim() === ''

  // Remove the block from the array
  const removeCount = (fromEnd - fromStart + 1) + (hasTrailingBlank ? 1 : 0)
  lines.splice(fromStart, removeCount)

  // Calculate insertion point (adjusted after removal)
  let insertAt: number
  if (position === 'before') {
    insertAt = toBlock.startLine - 1
  } else {
    insertAt = toBlock.endLine // after the last line of the target block
  }

  // Adjust for the removal if it was before the insertion point
  if (fromStart < insertAt) {
    insertAt -= removeCount
  }

  // Ensure blank line separation
  const insertLines = [...blockLines, '']
  lines.splice(insertAt, 0, ...insertLines)

  const newDoc = lines.join('\n')
  view.dispatch({
    changes: { from: 0, to: doc.length, insert: newDoc },
  })
}

function handleMediaDrag(fromLine: number, toLine: number, position: 'before' | 'after') {
  const view = editorView.value
  if (!view) return

  const doc = view.state.doc.toString()
  const lines = doc.split('\n')

  const fromIdx = fromLine - 1
  let toIdx = toLine === -1 ? lines.length - 1 : toLine - 1
  if (fromIdx < 0 || fromIdx >= lines.length) return
  if (toIdx < 0 || toIdx >= lines.length) return
  if (fromIdx === toIdx) return

  // Find the block boundary around the target line.
  // If toIdx is inside an indented block (like #figure), find the
  // start/end of that block so we insert outside it.
  if (position === 'before') {
    // Scan backwards to find the block start (line starting at column 0)
    while (toIdx > 0 && lines[toIdx].match(/^\s/) && !lines[toIdx].match(/^\S/)) {
      toIdx--
    }
  } else {
    // Scan forwards to find the block end
    let endIdx = toIdx
    while (endIdx + 1 < lines.length && lines[endIdx + 1].match(/^\s+\S/)) {
      endIdx++
    }
    toIdx = endIdx
  }

  // Don't move into ourselves
  if (fromIdx === toIdx) return

  // Remove the source line
  const [movedLine] = lines.splice(fromIdx, 1)

  // Calculate new insertion index (adjusted after removal)
  let insertIdx = toIdx
  if (fromIdx < toIdx) insertIdx--
  if (position === 'after') insertIdx++

  lines.splice(insertIdx, 0, movedLine)

  const newDoc = lines.join('\n')
  view.dispatch({
    changes: { from: 0, to: doc.length, insert: newDoc },
  })
}



// --- Import .typ file ---
function handleImportFile(content: string) {
  body.value = content
  const view = editorView.value
  if (view) {
    view.dispatch({
      changes: { from: 0, to: view.state.doc.length, insert: content },
    })
  }
}

// --- TypstToolbar + SelectionFormatBar + SlashCommandPopover handlers ---

/** Maps insertion IDs to their sakka.typ import symbol. */
const SAKKA_IMPORT_MAP: Record<string, string> = {
  media: 'media',
  youtube: 'youtube',
  accordion: 'accordion',
  callout: 'callout',
  carousel: 'carousel',
  compare: 'compare',
  sorttable: 'sort-table',
}

/**
 * Insert a snippet by id, honouring wrapper/prefix/snippet styles.
 * Also strips a leading /word slash-command prefix if the cursor is
 * immediately after one (safe to call from both toolbar clicks and
 * slash command picks).
 */
function handleInsertSnippet(id: string) {
  const view = editorView.value
  if (!view) return
  const item = TYPST_INSERTIONS.find(x => x.id === id)
  if (!item) return

  // Remove slash-command prefix if present at cursor
  const cursorHead = view.state.selection.main.head
  const cursorLine = view.state.doc.lineAt(cursorHead)
  const lineUpToCursor = view.state.sliceDoc(cursorLine.from, cursorHead)
  const slashMatch = lineUpToCursor.match(/\/\w*$/)
  if (slashMatch && slashMatch.index !== undefined) {
    const slashStart = cursorLine.from + slashMatch.index
    view.dispatch({ changes: { from: slashStart, to: cursorHead, insert: '' } })
    editorTabRef.value?.hideSlash()
  }

  // Re-read selection after possible slash deletion
  const sel = view.state.selection.main
  const selectionText = view.state.sliceDoc(sel.from, sel.to)
  let snippet: string
  let insertFrom = sel.from
  let insertTo = sel.to
  let cursorAfter: number | undefined

  if (item.wrapper) {
    snippet = `${item.wrapper}${selectionText}${item.wrapper}`
    cursorAfter = sel.from + item.wrapper.length + selectionText.length
  } else if (item.prefix) {
    const line = view.state.doc.lineAt(sel.from)
    insertFrom = line.from
    insertTo = line.from
    snippet = item.prefix
    cursorAfter = line.from + item.prefix.length
  } else if (item.snippet) {
    const placeholderIdx = item.snippet.indexOf('$0')
    snippet = item.snippet.replace('$0', '')
    cursorAfter = placeholderIdx >= 0 ? sel.from + placeholderIdx : sel.from + snippet.length
    insertTo = sel.from
  } else {
    return
  }

  // Auto-import sakka.typ symbols where needed
  if (SAKKA_IMPORT_MAP[id]) ensureSakkaImport(view, SAKKA_IMPORT_MAP[id])

  view.dispatch({
    changes: { from: insertFrom, to: insertTo, insert: snippet },
    selection: cursorAfter != null ? { anchor: cursorAfter } : undefined,
  })
  view.focus()
}

/** Selection format bar uses the same wrap/snippet machinery. */
function handleSelectionFormat(id: string) {
  handleInsertSnippet(id)
}

// --- Phase 3: derived state for new scaffolding components ---
const saveStateForRail = computed<'saved' | 'dirty' | 'error'>(() => {
  if (error.value) return 'error'
  if (isDirty.value) return 'dirty'
  return 'saved'
})

const formattedLastSaved = computed(() => {
  if (!lastSavedAt.value) return ''
  return `saved ${formatRelative(new Date(lastSavedAt.value).toISOString())}`
})

const wordCount = computed(() =>
  (body.value || '').trim().split(/\s+/).filter(Boolean).length
)

const attachmentsCount = computed(() => {
  const refs = new Set<string>()
  const re = /#media\("([^"]+)"\)/g
  let m
  while ((m = re.exec(body.value || '')) !== null) refs.add(m[1])
  return refs.size
})

function forceSave() {
  if (postStatus.value === 'draft') saveDraft()
  else updatePublished()
}

function handleSlugRename(newSlug: string) {
  customSlug.value = newSlug
  slugManuallyEdited.value = true
  if (postStatus.value === 'draft') saveDraft()
  else updatePublished()
}

// Load media when switching to Attachments tab for the first time
watch(activeTab, (tab) => {
  if (tab === 'attachments') loadMediaPanel()
})

function handleDuplicate() {
  // Stub for Phase 3 — full implementation lands when Settings tab arrives
  console.warn('Duplicate not yet implemented')
}

async function confirmDelete() {
  if (window.confirm('Delete this post? It moves to trash.')) {
    handleDelete()
  }
}

// --- Dialogs (from ··· menu) ---
const openDialog = ref<'publish' | 'license' | 'cover' | 'editor-settings' | null>(null)

// --- Focus mode (full-pane editor or preview with tab switching) ---
type FocusMode = null | 'editor' | 'preview'
const focusMode = ref<FocusMode>(null)

function enterFocus(mode: 'editor' | 'preview') {
  focusMode.value = mode
}
function exitFocus() {
  focusMode.value = null
}

// Preview visibility: accounts for split, tab, and focus modes
const previewVisible = computed(() => {
  if (focusMode.value === 'preview') return true
  if (!showPreview.value || diffMode.value) return false
  if (previewLayout.value === 'tab') return previewTabActive.value === 'preview'
  return true // split mode
})

const previewIsFullWidth = computed(() =>
  focusMode.value === 'preview' || previewLayout.value === 'tab'
)

/** Re-read settings from localStorage after the settings dialog closes */
function syncSettings() {
  previewLayout.value = (localStorage.getItem(STORAGE_KEYS.EDITOR_PREVIEW_LAYOUT) as 'split' | 'tab') || 'split'
  splitLocked.value = localStorage.getItem(STORAGE_KEYS.EDITOR_SPLIT_LOCKED) === '1'
  splitRatio.value = parseFloat(localStorage.getItem(STORAGE_KEYS.EDITOR_SPLIT) ?? '50')
  sidebarModeRef.value = (localStorage.getItem(STORAGE_KEYS.SIDEBAR_MODE) as 'inline' | 'floating') || 'inline'
  wordWrap.value = localStorage.getItem(STORAGE_KEYS.EDITOR_WORDWRAP) === '1'
  fontSize.value = parseInt(localStorage.getItem(STORAGE_KEYS.EDITOR_FONTSIZE) ?? '13', 10)
}

// Sidebar mode
const sidebarModeRef = ref<'inline' | 'floating'>(
  (localStorage.getItem(STORAGE_KEYS.SIDEBAR_MODE) as 'inline' | 'floating') || 'inline'
)
const sidebarIsFloating = computed(() => !!focusMode.value || sidebarModeRef.value === 'floating')


const splitZoneRef = ref<HTMLElement | null>(null)
const { ratio: splitRatio, locked: splitLocked, dragging: splitDragging, startDrag: startSplitDrag, resetRatio: resetSplitRatio, toggleLock: toggleSplitLock } = useResizableSplit(editorView)

// --- Panel / UI ---
function toggleLayoutMode() {
  layoutEditMode.value = !layoutEditMode.value
}

// --- Keyboard shortcuts ---
useEditorKeybindings({
  isEditing, isDirty, postStatus,
  showPreview, showSidebar, activePanel, layoutEditMode, showMediaPicker, diffMode, focusMode,
  saveDraft, updatePublished, toggleLayoutMode, exitDiffMode,
})

// --- Load ---
let ready = false
onMounted(async () => {
  listTags().then(t => { allTags.value = t }).catch((e) => { console.warn('Failed to load tags:', e) })
  const settingsPromise = getSettings().catch(() => null)

  try {
    allSpaces.value = await listSpaces()

    if (selectedSpace.value) {
      categories.value = await listCategories(selectedSpace.value)
    }

    if (paramSpace && paramCategory && paramSlug) {
      const post = await getPost(paramSpace, paramCategory, paramSlug)
      loadPost(post, paramSlug)
      draftAutosave.setServerHash(post.title, post.body)
      takeSnapshot()
    }

    draftAutosave.loadDraft()
    if (isNew.value) takeSnapshot()
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to load')
  } finally {
    const settings = await settingsPromise
    loading.value = false
    await nextTick()

    // Set CSS var for floating sidebar top offset (below the toolbar)
    if (toolbarRef.value) {
      const bottom = toolbarRef.value.getBoundingClientRect().bottom
      document.documentElement.style.setProperty('--editor-toolbar-bottom', `${bottom}px`)
    }

    await initCM({
      enabled: settings?.config.editor?.tinymist_lsp ?? false,
      projectRootUri: settings?.project_root_uri ?? '',
      space: paramSpace ?? '',
      category: paramCategory ?? '',
      slug: paramSlug ?? '',
    })
    ready = true

    // Load theme CSS for preview (non-blocking)
    const themeName = settings?.config.default_theme ?? 'vanilla-base'
    getThemeFile(themeName, 'static/style.css')
      .then(f => { previewThemeCss.value = f.content })
      .catch(() => {})

    // Load cached preview from IndexedDB (instant if body matches)
    // then compile fresh if needed
    if (showPreview.value) {
      await loadPreviewCache()
      compilePreview()
    }
  }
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
    if (!categories.value.some(c => c.slug === selectedCategory.value)) {
      selectedCategory.value = ''
    }
  } catch {
    categories.value = []
  }
})

onBeforeUnmount(() => {
  document.documentElement.style.removeProperty('--editor-toolbar-bottom')
  layoutEditMode.value = false
  destroyCM()
  es.editorView.value = null
  destroyMergeView()
  cleanupPreview()
  draftAutosave.cleanup()
  resetState()
})

// Autosave on frontmatter changes
watch([title, selectedSpace, selectedCategory, date, tags, draft, summary, customSlug, slugEditing, publishAt, visibility, sticky, license, cover], () => {
  if (ready) scheduleAutosave()
})

// --- Panel switching ---
watch(showPreview, (on) => {
  localStorage.setItem(STORAGE_KEYS.EDITOR_PREVIEW, on ? '1' : '0')
  if (on) {
    compilePreview()
  } else {
    focusMode.value = null
    previewTabActive.value = 'editor' // reset tab so it opens on editor next time
  }
})

watch(showSidebar, (on) => {
  localStorage.setItem(STORAGE_KEYS.EDITOR_SIDEBAR, on ? '1' : '0')
})

function toggleMetadata() {
  showMetadata.value = !showMetadata.value
  localStorage.setItem(STORAGE_KEYS.EDITOR_METADATA, showMetadata.value ? '1' : '0')
}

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
</script>

<template>
  <!-- Full-viewport wrapper — EditorPage owns its own chrome (no bundle sidebar) -->
  <div class="h-screen flex overflow-hidden bg-[#fbfaf6]">

    <!-- Left app rail (Phase 3 scaffolding) -->
    <LeftAppRail
      :save-state="saveStateForRail"
      :show-preview="showPreview"
      :show-rail="showRightRail"
      :focus-mode-available="activeTab === 'editor'"
      :user-initial="userInitial"
      @go-back="goBack"
      @force-save="forceSave"
      @toggle-preview="showPreview = !showPreview"
      @toggle-rail="showRightRail = !showRightRail"
      @enter-focus="enterFocus('editor')"
      @open-prefs="openDialog = 'editor-settings'"
      @open-avatar-menu="avatarMenuOpen = !avatarMenuOpen"
    />

    <!-- Main column: everything that was previously root content -->
    <div class="flex-1 flex flex-col overflow-hidden">

    <!-- Top bar (Phase 3 scaffolding) -->
    <TopBar
      :space="selectedSpace"
      :category="selectedCategory"
      :slug="slug"
      :saved-at="formattedLastSaved"
      @navigate="q => router.push({ path: backTarget, query: q })"
    />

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
  <div v-else class="flex-1 flex flex-col overflow-hidden relative">
    <!-- Toolbar -->
    <div ref="toolbarRef">
    <EditorToolbar
      :saving="saving"
      :can-save="canSave"
      :is-dirty="isDirty"
      :is-editing="isEditing"
      :show-preview="showPreview"
      :show-sidebar="showSidebar"
      :show-metadata="showMetadata"
      :post-status="postStatus"
      :has-scheduled-date="hasScheduledDate"
      @go-back="goBack"
      @navigate="q => router.push({ path: backTarget, query: q })"
      @toggle-preview="showPreview = !showPreview"
      @toggle-sidebar="showSidebar = !showSidebar"
      @toggle-metadata="toggleMetadata"
      @toggle-layout="toggleLayoutMode"
      @open-publish-settings="openDialog = 'publish'"
      @open-license="openDialog = 'license'"
      @open-cover="openDialog = 'cover'"
      @open-editor-settings="openDialog = 'editor-settings'"
      @delete="handleDelete"
      @save-draft="saveDraft"
      @publish="publish"
      @schedule="schedule"
      @update="updatePublished"
    />
    </div>

    <!-- Manuscript head (Phase 3 scaffolding) -->
    <ManuscriptHead
      :post-id="postId"
      :space="selectedSpace"
      :category="selectedCategory"
      :slug="slug"
      :title="title"
      :summary="summary"
      :tags="tags"
      :published-at="publishAt || date"
      :word-count="wordCount"
      :status="postStatus"
      @update:title="title = $event"
      @update:summary="summary = $event"
      @update:tags="tags = $event"
      @duplicate="handleDuplicate"
      @delete="confirmDelete"
    />

    <!-- Tab strip (Phase 3 scaffolding) -->
    <EditorTabStrip
      :active-tab="activeTab"
      :attachments-count="attachmentsCount"
      :versions-count="historyEntries.length"
      :can-save="canSave"
      :is-dirty="isDirty"
      :saving="saving"
      :post-status="postStatus"
      @change-tab="setTab"
      @save-draft="saveDraft"
      @update="updatePublished"
    />

    <!-- Editor tab content -->
    <template v-if="activeTab === 'editor'">

    <!-- EditorTab: TypstToolbar + floating SelectionFormatBar + SlashCommandPopover -->
    <!-- Slots intentionally empty — existing editor body follows below (Phase 3 companion pattern) -->
    <EditorTab
      ref="editorTabRef"
      :show-preview="showPreview"
      :focused="!!focusMode"
      @insert-snippet="handleInsertSnippet"
      @selection-format="handleSelectionFormat"
    >
      <template #editor-pane><!-- existing editor pane is rendered below --></template>
      <template #preview-pane><!-- existing preview pane is rendered below --></template>
    </EditorTab>

    <!-- Error -->
    <div v-if="error" class="px-6 py-2 bg-red-50 text-red-700 text-sm border-b border-red-200 flex items-center gap-2 shrink-0">
      {{ error }}
      <button class="ml-auto text-red-400 hover:text-red-600 bg-transparent border-none cursor-pointer text-xs" @click="error = ''">dismiss</button>
    </div>

    <!-- Draft recovery banner -->
    <div v-if="pendingDraft" class="px-4 py-2 bg-amber-50 border-b border-amber-200 flex items-center gap-2 shrink-0">
      <div class="i-carbon-warning-alt text-amber-500 text-base shrink-0"></div>
      <span class="text-xs text-amber-800">
        You have unsaved changes from {{ formatRelative(new Date(pendingDraft.timestamp).toISOString()) }}.
        The server version has changed since then.
      </span>
      <div class="flex-1"></div>
      <button
        class="px-2.5 py-1 text-xs rounded-md bg-amber-500 text-white hover:bg-amber-600 border-none cursor-pointer transition-colors"
        @click="draftAutosave.restoreDraft"
      >
        Restore my draft
      </button>
      <button
        class="px-2.5 py-1 text-xs rounded-md border border-amber-300 text-amber-700 bg-white hover:bg-amber-50 cursor-pointer transition-colors"
        @click="draftAutosave.discardDraft"
      >
        Discard
      </button>
    </div>

    <!-- Header-zone blocks (hidden in focus mode or when metadata collapsed) -->
    <div v-if="!focusMode && showMetadata" class="px-6 py-4 bg-white border-b border-gray-200 shrink-0 space-y-3">
      <template v-for="(bp, index) in headerBlocks" :key="bp.key">
        <!-- Hide LocationBlock for existing posts (slug editing is in the toolbar address bar) -->
        <div
          v-if="!(bp.key === 'location' && isEditing)"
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

    <!-- TODO(Phase 5): remove InsertToolbar entirely; superseded by TypstToolbar in EditorTab -->
    <InsertToolbar v-if="false" :editor-view="editorView" @open-media-picker="openMediaPicker($event || 'single')" @import-file="handleImportFile" />

    <!-- Focus mode tab bar -->
    <div v-if="focusMode" class="flex items-center bg-white border-b border-gray-200 shrink-0 px-3">
      <button
        class="px-4 py-1.5 text-xs border-b-2 bg-transparent border-none cursor-pointer transition-colors"
        :class="focusMode === 'editor'
          ? 'border-b-indigo-500 text-indigo-600 font-medium'
          : 'border-b-transparent text-gray-400 hover:text-gray-600'"
        @click="focusMode = 'editor'"
      >
        Editor
      </button>
      <button
        class="px-4 py-1.5 text-xs border-b-2 bg-transparent border-none cursor-pointer transition-colors"
        :class="focusMode === 'preview'
          ? 'border-b-indigo-500 text-indigo-600 font-medium'
          : 'border-b-transparent text-gray-400 hover:text-gray-600'"
        @click="focusMode = 'preview'; compilePreview()"
      >
        Preview
      </button>
      <div class="flex-1"></div>
      <button
        class="text-xs text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer px-2 py-1 rounded hover:bg-gray-100 transition-colors flex items-center gap-1"
        title="Exit focus mode (Escape)"
        @click="exitFocus"
      >
        <div class="i-carbon-minimize text-sm"></div>
        Exit focus
      </button>
    </div>

    <!-- Tab mode tab bar (not focus mode — header/format bar stay visible) -->
    <div v-if="showPreview && previewLayout === 'tab' && !focusMode" class="flex items-center bg-white border-b border-gray-200 shrink-0 px-3">
      <button
        class="px-4 py-1.5 text-xs border-b-2 bg-transparent border-none cursor-pointer transition-colors"
        :class="previewTabActive === 'editor'
          ? 'border-b-indigo-500 text-indigo-600 font-medium'
          : 'border-b-transparent text-gray-400 hover:text-gray-600'"
        @click="previewTabActive = 'editor'"
      >
        Editor
      </button>
      <button
        class="px-4 py-1.5 text-xs border-b-2 bg-transparent border-none cursor-pointer transition-colors"
        :class="previewTabActive === 'preview'
          ? 'border-b-indigo-500 text-indigo-600 font-medium'
          : 'border-b-transparent text-gray-400 hover:text-gray-600'"
        @click="previewTabActive = 'preview'; compilePreview()"
      >
        Preview
      </button>
    </div>

    <!-- Editor + Panels -->
    <div class="flex-1 flex overflow-hidden relative">
      <!-- Split zone: editor + handle + preview (excludes sidebar for ratio math) -->
      <div ref="splitZoneRef" class="flex-1 flex overflow-hidden min-w-0">
        <!-- Editor pane -->
        <div
          class="overflow-hidden relative min-w-0"
          :class="[
            focusMode === 'preview' ? 'hidden' : '',
            showPreview && previewLayout === 'tab' && !focusMode && previewTabActive !== 'editor' ? 'hidden' : '',
          ]"
          :style="showPreview && previewLayout === 'split' && !focusMode && !diffMode ? { flex: splitRatio + ' 1 0%', overflow: 'hidden' } : { flex: 1 }"
          v-show="!diffMode || focusMode === 'editor'"
          @dragenter="onEditorDragEnter"
          @dragleave="onEditorDragLeave"
          @dragover="onEditorDragOver"
          @drop="onEditorDrop"
        >
          <div ref="editorRef" class="w-full h-full" :class="splitDragging ? 'pointer-events-none' : ''"></div>
          <div
            v-if="draggingFile"
            class="absolute inset-0 bg-indigo-500/10 border-2 border-dashed border-indigo-400 rounded-lg flex items-center justify-center z-10 pointer-events-none"
          >
            <span class="text-indigo-600 font-medium text-sm bg-white/90 px-4 py-2 rounded-lg shadow-sm">
              Drop to upload &amp; insert
            </span>
          </div>
        </div>

        <!-- Drag handle (only in normal split mode) -->
        <div
          v-if="showPreview && previewLayout === 'split' && !diffMode && !focusMode"
          class="w-1.5 shrink-0 relative group flex items-center justify-center"
          :class="splitLocked
            ? 'cursor-default bg-gray-100'
            : splitDragging ? 'cursor-col-resize bg-indigo-400' : 'cursor-col-resize bg-gray-200 hover:bg-indigo-300'"
          style="transition: background-color 0.15s"
          @mousedown="!splitLocked && splitZoneRef && startSplitDrag($event, splitZoneRef)"
          @dblclick="splitLocked ? undefined : resetSplitRatio()"
          :title="splitLocked ? 'Split locked' : 'Drag to resize, double-click to reset'"
        >
          <div
            v-if="!splitLocked"
            class="absolute w-5 h-5 rounded-full border-2 flex items-center justify-center z-10 transition-colors"
            :class="splitDragging
              ? 'bg-indigo-500 border-indigo-600 text-white'
              : 'bg-white border-gray-300 text-gray-400 group-hover:border-indigo-400 group-hover:text-indigo-500'"
          >
            <div class="i-carbon-draggable text-[10px]"></div>
          </div>
        </div>

        <!-- Diff view -->
        <DiffBanner
          v-if="diffMode && !focusMode"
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

        <!-- Preview pane (split, tab, or focus:preview) -->
        <div
          v-if="previewVisible"
          class="bg-white flex flex-col min-w-0 relative"
          :style="previewIsFullWidth ? { flex: 1 } : { flex: (100 - splitRatio) + ' 1 0%' }"
        >
          <!-- Preview header (only in split mode) -->
          <div v-if="previewLayout === 'split' && !focusMode" class="px-3 py-1.5 border-b border-gray-100 text-xs text-gray-400 flex items-center gap-2 shrink-0">
            Preview
            <span v-if="previewStatus === 'compiling'" class="text-amber-500">Compiling...</span>
            <span v-else-if="previewStatus === 'error'" class="text-red-500">Error</span>
            <div class="flex-1"></div>
            <!-- Preview mode toggles: hand (grab-scroll) and edit (image editing) -->
            <button
              class="bg-transparent border-none cursor-pointer px-1.5 py-0.5 rounded transition-colors flex items-center gap-1"
              :class="previewMode === 'pan' ? 'text-indigo-500 bg-indigo-50' : 'text-gray-300 hover:text-gray-500 hover:bg-gray-100'"
              :title="previewMode === 'pan' ? 'Exit pan mode' : 'Pan (grab to scroll)'"
              @click="setPreviewMode('pan')"
            >
              <div class="i-carbon-touch-1 text-base"></div>
            </button>
            <button
              class="bg-transparent border-none cursor-pointer px-1.5 py-0.5 rounded transition-colors flex items-center gap-1"
              :class="previewMode === 'block' ? 'text-indigo-500 bg-indigo-50' : 'text-gray-300 hover:text-gray-500 hover:bg-gray-100'"
              :title="previewMode === 'block' ? 'Exit block editing' : 'Block mode (edit elements)'"
              @click="setPreviewMode('block')"
            >
              <div class="i-sakka-block-grab text-base"></div>
            </button>
            <button
              class="bg-transparent border-none cursor-pointer p-0.5 rounded hover:bg-gray-100 transition-colors"
              :class="splitLocked ? 'text-amber-400 hover:text-amber-500' : 'text-gray-300 hover:text-gray-500'"
              :title="splitLocked ? 'Unlock split ratio' : 'Lock split ratio'"
              @click="toggleSplitLock"
            >
              <div :class="splitLocked ? 'i-carbon-locked' : 'i-carbon-unlocked'" class="text-sm"></div>
            </button>
            <button
              class="text-gray-300 hover:text-gray-500 bg-transparent border-none cursor-pointer p-0.5 rounded hover:bg-gray-100 transition-colors"
              title="Focus preview"
              @click="enterFocus('preview')"
            >
              <div class="i-carbon-maximize text-sm"></div>
            </button>
          </div>
          <PreviewPane
            :html="previewHtml"
            :mode="previewMode"
            :blocks="previewBlocks"
            :theme-css="previewThemeCss"
            class="flex-1"
            :class="splitDragging ? 'pointer-events-none' : ''"
            @media-click="handleImageClick"
            @media-drag="handleMediaDrag"
            @block-drag="handleBlockDrag"
          />

          <!-- Image editor: docked bottom panel in split mode, floating popover in focus/tab -->
          <ImageEditPanel
            v-if="editingImage && imageEditorIsDocked"
            :params="editingImage.params"
            @update="handleImageUpdate"
            @close="closeImageEditor"
          />
          <ImageEditPopover
            v-if="editingImage && !imageEditorIsDocked"
            :params="editingImage.params"
            :top="editingImage.top ?? 100"
            :left="editingImage.left ?? 100"
            @update="handleImageUpdate"
            @close="closeImageEditor"
          />
        </div>
      </div>

      <!-- Inline sidebar -->
      <EditorSidebar
        v-if="showSidebar && !sidebarIsFloating"
        :body="body"
        :is-editing="isEditing"
        :media-items="allMedia"
        :media-loading="mediaLoading"
        :history-entries="historyEntries"
        :history-loading="historyLoading"
        :active-version-id="diffVersionId"
        :diff-loading="diffLoading"
        @media-insert="handleMediaInsert"
        @media-find="handleMediaFind"
        @media-changed="handleMediaChanged"
        @enter-diff="enterDiffMode"
        @load-history="loadHistory"
        @load-media="loadMediaPanel"
        @close="showSidebar = false"
      />

    </div>

    <!-- Floating sidebar (teleports to body) -->
    <EditorSidebar
      v-if="showSidebar && sidebarIsFloating"
      :body="body"
      :is-editing="isEditing"
      :force-floating="true"
      :media-items="allMedia"
      :media-loading="mediaLoading"
      :history-entries="historyEntries"
      :history-loading="historyLoading"
      :active-version-id="diffVersionId"
      :diff-loading="diffLoading"
      @media-insert="handleMediaInsert"
      @media-find="handleMediaFind"
      @media-changed="handleMediaChanged"
      @enter-diff="enterDiffMode"
      @load-history="loadHistory"
      @load-media="loadMediaPanel"
      @close="showSidebar = false"
    />

    <!-- Status bar -->
    <EditorStatusBar :save-status="saveStatus" :is-dirty="isDirty" :cursor="cursorPos" :last-saved-at="lastSavedAt" />

    <!-- Media picker modal -->
    <BaseModal
      v-if="showMediaPicker"
      :title="mediaPickerMode === 'carousel' ? 'Select Carousel Images' : mediaPickerMode === 'compare' ? 'Select Before & After' : 'Select Image'"
      width="640px"
      max-height="80vh"
      @close="showMediaPicker = false"
    >
      <MediaBrowser
        :media-items="allMedia"
        :loading="mediaLoading"
        :body="body"
        :space="selectedSpace"
        :multi-select="mediaPickerMode !== 'single'"
        :min-select="mediaPickerMode === 'compare' ? 2 : 2"
        :snippet-type="mediaPickerMode !== 'single' ? mediaPickerMode : undefined"
        class="h-full"
        @select="handleMediaSelect"
        @multi-select="handleMultiMediaSelect"
        @find="handleMediaFind"
        @media-changed="handleMediaChanged"
      />
    </BaseModal>

    <!-- Settings dialogs (from ··· menu) -->
    <EditorDialog v-if="openDialog === 'publish'" title="Publish Settings" @close="openDialog = null">
      <PublishingBlock zone="panel" />
    </EditorDialog>

    <EditorDialog v-if="openDialog === 'license'" title="License" @close="openDialog = null">
      <LicenseBlock zone="panel" />
    </EditorDialog>

    <EditorDialog v-if="openDialog === 'cover'" title="Cover Image" @close="openDialog = null">
      <CoverBlock zone="panel" />
    </EditorDialog>

    <EditorSettingsDialog v-if="openDialog === 'editor-settings'" @change="syncSettings" @clear-cache="clearAllPreviewCaches(); compilePreview()" @close="syncSettings(); openDialog = null" />

    </template><!-- end v-if="activeTab === 'editor'" -->
    <AttachmentsTab
      v-else-if="activeTab === 'attachments'"
      :body="body"
      :space="selectedSpace"
      :media-items="allMedia"
      :loading="mediaLoading"
      @insert-at-cursor="handleMediaInsert"
      @find-in-post="handleMediaFind"
      @media-changed="handleMediaChanged"
    />
    <div v-else-if="activeTab === 'versions'" class="flex-1 flex items-center justify-center text-gray-400 text-sm">
      Versions tab — coming in next phase
    </div>
    <SettingsTab
      v-else-if="activeTab === 'settings'"
      @publish="publish"
      @schedule="schedule"
      @rename-slug="handleSlugRename"
      @delete="handleDelete"
    />

  </div><!-- end v-else editor outer -->
    </div><!-- end main column -->
  </div><!-- end root flex-row -->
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
/* ── LSP hover tooltip ───────────────────────────────────────────── */
.cm-tooltip .documentation {
  max-width: 480px;
  max-height: 360px;
  overflow-y: auto;
  padding: 10px 14px;
  font-size: 13px;
  line-height: 1.6;
  font-family: ui-sans-serif, system-ui, sans-serif;
  background: #1e1e2e;
  color: #cdd6f4;
  border: 1px solid #45475a;
  border-radius: 8px;
  box-shadow: 0 6px 20px rgba(0, 0, 0, 0.5);
}
.cm-tooltip .documentation::-webkit-scrollbar { width: 5px; }
.cm-tooltip .documentation::-webkit-scrollbar-thumb {
  background: rgba(255, 255, 255, 0.15); border-radius: 3px;
}

/* Typography */
.cm-tooltip .documentation p { margin: 0 0 8px; }
.cm-tooltip .documentation p:last-child { margin-bottom: 0; }
.cm-tooltip .documentation strong { color: #f5c2e7; }
.cm-tooltip .documentation em { color: #a6e3a1; font-style: italic; }
.cm-tooltip .documentation a { color: #89b4fa; text-decoration: none; }
.cm-tooltip .documentation a:hover { text-decoration: underline; }
.cm-tooltip .documentation hr {
  border: none; border-top: 1px solid #45475a;
  margin: 8px 0;
}

/* Headings */
.cm-tooltip .documentation h1 {
  font-size: 15px; font-weight: 600; color: #cba6f7;
  margin: 12px 0 6px; border-bottom: 1px solid #45475a; padding-bottom: 4px;
}
.cm-tooltip .documentation h2 {
  font-size: 13px; font-weight: 600; color: #89b4fa;
  margin: 10px 0 4px;
}

/* Lists */
.cm-tooltip .documentation ul, .cm-tooltip .documentation ol {
  margin: 4px 0 8px; padding-left: 20px;
}
.cm-tooltip .documentation li { margin: 2px 0; }

/* Inline code */
.cm-tooltip .documentation code {
  font-family: ui-monospace, 'SF Mono', 'Cascadia Code', monospace;
  font-size: 12px;
  background: rgba(255, 255, 255, 0.08);
  padding: 1px 5px;
  border-radius: 3px;
  color: #fab387;
}

/* Code blocks */
.cm-tooltip .documentation pre {
  margin: 6px 0;
  padding: 8px 10px;
  background: #11111b;
  border: 1px solid rgba(255, 255, 255, 0.06);
  border-radius: 6px;
  overflow-x: auto;
  line-height: 1.5;
}
.cm-tooltip .documentation pre code {
  background: transparent;
  padding: 0;
  color: #cdd6f4;
}

/* ── Tabbed tooltip layout ──────────────────────────────────────── */
.cm-tooltip .documentation.tt-tabbed {
  padding: 0;
  display: flex;
  flex-direction: column;
  max-height: 400px;
  min-width: 380px;
}
.cm-tooltip .tt-sig {
  padding: 8px 12px;
  background: #11111b;
  border-bottom: 1px solid #45475a;
  font-family: ui-monospace, 'SF Mono', 'Cascadia Code', monospace;
  font-size: 12px;
  line-height: 1.5;
  color: #cdd6f4;
  overflow-x: auto;
  white-space: pre;
  flex-shrink: 0;
}
.cm-tooltip .tt-sig .typ-keyword { color: #cba6f7; }
.cm-tooltip .tt-sig .typ-func { color: #89b4fa; }
.cm-tooltip .tt-sig .typ-type { color: #f9e2af; }
.cm-tooltip .tt-sig .typ-string { color: #a6e3a1; }
.cm-tooltip .tt-sig .typ-number { color: #fab387; }
.cm-tooltip .tt-sig .typ-comment { color: #6c7086; font-style: italic; }
.cm-tooltip .tt-sig .typ-punct { color: #9399b2; }
.cm-tooltip .tt-sig .typ-param { color: #f38ba8; }
.cm-tooltip .tt-sig .typ-operator { color: #94e2d5; }
.cm-tooltip .tt-tabs {
  display: flex;
  gap: 0;
  background: #181825;
  border-bottom: 1px solid #45475a;
  padding: 0 8px;
  flex-shrink: 0;
}
.cm-tooltip .tt-tab {
  padding: 5px 12px;
  font-size: 10px;
  font-weight: 500;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: #585b70;
  cursor: pointer;
  border: none;
  background: transparent;
  border-bottom: 2px solid transparent;
  transition: all 0.15s;
}
.cm-tooltip .tt-tab:hover { color: #a6adc8; }
.cm-tooltip .tt-tab.active { color: #89b4fa; border-bottom-color: #89b4fa; }
.cm-tooltip .tt-body {
  padding: 10px 12px;
  max-height: 280px;
  overflow-y: auto;
  flex: 1;
}
.cm-tooltip .tt-body::-webkit-scrollbar { width: 5px; }
.cm-tooltip .tt-body::-webkit-scrollbar-thumb { background: rgba(255,255,255,0.15); border-radius: 3px; }

/* Typst syntax highlighting in code blocks (typc = expressions, typst = markup) */
.cm-tooltip .documentation pre code .typ-keyword { color: #cba6f7; }
.cm-tooltip .documentation pre code .typ-func { color: #89b4fa; }
.cm-tooltip .documentation pre code .typ-type { color: #f9e2af; }
.cm-tooltip .documentation pre code .typ-string { color: #a6e3a1; }
.cm-tooltip .documentation pre code .typ-number { color: #fab387; }
.cm-tooltip .documentation pre code .typ-comment { color: #6c7086; font-style: italic; }
.cm-tooltip .documentation pre code .typ-punct { color: #9399b2; }
.cm-tooltip .documentation pre code .typ-param { color: #f38ba8; }
.cm-tooltip .documentation pre code .typ-operator { color: #94e2d5; }
</style>
