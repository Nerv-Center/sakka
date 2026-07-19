<script setup lang="ts">
/* theme-palette-file: the post editor is a full-viewport (bareLayout) writing
   room that stays light by design — it frames a literal white blog-preview pane
   and a CodeMirror surface. Adapting it to dark mode is a separate focused pass
   (the editor surface + CodeMirror theme decided together), not part of the
   admin-chrome sweep, so this file is exempt from the gray/accent token rules. */
import { ref, computed, watch, onMounted, onBeforeUnmount, nextTick } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  getPost, listSpaces, listCategories, listTags,
  getPostHistory, getSettings, getThemeFile, createCategory,
  getMySpacePermission,
} from '@/api/client'
import { isDailyNoteSlug, formatDateTitle } from '@/utils/daily-note'
import type { VersionEntry } from '@/api/types'
import { toErrorMessage } from '@/utils/error'
import EditorStatusBar from '@/components/editor/EditorStatusBar.vue'
import EditorDialog from '@/components/ui/EditorDialog.vue'
import PublishingBlock from '@/components/editor/PublishingBlock.vue'
import LicenseBlock from '@/components/editor/LicenseBlock.vue'
import CoverBlock from '@/components/editor/CoverBlock.vue'
import QuickSettingsPopover from '@/components/editor/QuickSettingsPopover.vue'
import { useLocale } from '@/composables/useLocale'
import { useI18n } from 'vue-i18n'
import { useEditorState } from '@/composables/useEditorState'
import { useFormSnapshot } from '@/composables/useFormSnapshot'
import { useEditorPreview } from '@/composables/useEditorPreview'
import { useEditorPrefs } from '@/composables/useEditorPrefs'
import { useDraftAutosave } from '@/composables/useDraftAutosave'
import { useLiveBackendAutosave } from '@/composables/useLiveBackendAutosave'
import { useMediaDragDrop } from '@/composables/useMediaDragDrop'
import { useCodemirror } from '@/composables/useCodemirror'
import { useEditorSave } from '@/composables/useEditorSave'
import { useEditorKeybindings } from '@/composables/useEditorKeybindings'
import { useEditorMedia } from '@/composables/useEditorMedia'
import { useResizableSplit } from '@/composables/useResizableSplit'
import { STORAGE_KEYS } from '@/utils/storage-keys'
import { resolveAutosaveInterval } from '@/utils/autosave-interval'
import { applyChromeToggle } from '@/utils/editor-chrome-toggle'
import { countWords } from '@/utils/word-count'
import { parseMediaCall, replaceMediaOnLine, type MediaParams } from '@/editor/mediaParams'
import { ensureSakkaImport } from '@/editor/ensureImport'
import ImageEditPanel from '@/components/editor/ImageEditPanel.vue'
import ImageEditPopover from '@/components/editor/ImageEditPopover.vue'
import PreviewPane from '@/components/editor/PreviewPane.vue'
import LeftAppRail from '@/components/editor/LeftAppRail.vue'
import TopBar from '@/components/editor/TopBar.vue'
import ManuscriptHead from '@/components/editor/ManuscriptHead.vue'
import NoteHead from '@/components/editor/NoteHead.vue'
import WikiPageHead from '@/components/editor/WikiPageHead.vue'
import EditorTabStrip from '@/components/editor/EditorTabStrip.vue'
import EditorTab from '@/components/editor/EditorTab.vue'
import OutlinePanel from '@/components/editor/OutlinePanel.vue'
import EditorMetaRail from '@/components/editor/EditorMetaRail.vue'
import EditorSidebar from '@/components/editor/EditorSidebar.vue'
import { useEditorTabs } from '@/composables/useEditorTabs'
import { useEditorKind } from '@/composables/useEditorKind'
import { useNotesEditor } from '@/composables/useNotesEditor'
import { useWikiHierarchy } from '@/composables/useWikiHierarchy'
import { useContributors } from '@/composables/useContributors'
import NavigatorPanel from '@/components/editor/NavigatorPanel.vue'
import AttachmentsTab from '@/components/editor/AttachmentsTab.vue'
import VersionsTab from '@/components/editor/VersionsTab.vue'
import SettingsTab from '@/components/editor/SettingsTab.vue'
import PublishConfirmModal from '@/components/editor/PublishConfirmModal.vue'
import { TYPST_INSERTIONS } from '@/editor/typstInsertions'

const { t } = useI18n()
const { formatRelative } = useLocale()

// --- Editor state (shared with blocks) ---
const es = useEditorState()
const {
  postId,
  title, summary, tags, selectedSpace, selectedCategory,
  customSlug, slugManuallyEdited, slugEditing, slug, date,
  draft, body, versionNote, publishAt, visibility, sticky, parentCategory, parentSlug, license, cover,
  allSpaces, categories, allTags,
  isNew, isEditing, effectiveSlug, postStatus, init: initState, loadPost, reset: resetState,
} = es

// --- Dirty tracking (snapshot-based) ---
const { isDirty, takeSnapshot } = useFormSnapshot(() => [
  title.value, body.value, tags.value, summary.value,
  draft.value, date.value, publishAt.value, visibility.value,
  sticky.value, parentCategory.value, parentSlug.value, customSlug.value, license.value, cover.value,
  selectedSpace.value, selectedCategory.value,
])

const route = useRoute()
const router = useRouter()

// --- Back navigation ---
// The editor opens from within a space (or the house "New post"). Back returns
// to that space's Posts view in the scope-primary shell; with no space, fall
// back to the user's home (/home for contributors, /admin/posts for admins).
import { useAuth as _useAuthForBack } from '@/composables/useAuth'
const _auth = _useAuthForBack()
const backTarget = computed(() => {
  const space = (route.params.space as string | undefined) || selectedSpace.value
  if (space) return `/s/${space}/posts`
  return _auth.user.value?.role === 'admin' ? '/admin/posts' : '/home'
})
function goBack() {
  router.push(backTarget.value)
}

const { isBlogMode, isNotesMode, isWikiMode, isLiveMode } = useEditorKind()

// --- Notes-mode state (cache, autocomplete, navigation, timestamps) ---
const {
  notesCache,
  slugInfoMap,
  wikilinkSource,
  onWikilinkJump,
  onNavigateToTag,
  onMetaRailNavigate,
  postModified,
  noteUpdatedAt,
  navigatorOpen,
  navigatorSearch,
} = useNotesEditor({ selectedSpace, selectedCategory })

// --- Wiki-mode hierarchy (breadcrumbs + tree navigation source) ---
// Derived entirely from the existing useSpaceNotesCache — no extra fetches.
// Effective chain depth is hard-capped at 32 hops inside the composable as
// a cycle defense; the engine also rejects cycle-creating saves server-side.
const { ancestors: wikiAncestors } = useWikiHierarchy(selectedSpace)

const breadcrumbsForCurrent = computed(() => {
  if (!isWikiMode.value || !selectedCategory.value || !effectiveSlug.value) return []
  const chain = wikiAncestors(selectedCategory.value, effectiveSlug.value).value
  // A lone "current" crumb (top-level page, no ancestors) just duplicates the
  // title shown right below — only surface breadcrumbs for a real ancestor chain.
  if (chain.length <= 1) return []
  return chain.map((post, i) => ({
    slug: post.slug,
    label: post.title || post.slug,
    current: i === chain.length - 1,
  }))
})

function onNavigateToCrumb(slug: string) {
  const chain = wikiAncestors(selectedCategory.value, effectiveSlug.value).value
  const target = chain.find(p => p.slug === slug)
  if (target) {
    router.push(`/write/${selectedSpace.value}/${target.category_slug}/${target.slug}`)
  }
}

// --- Wiki-mode contributors (avatar stack + "edited by" line) ---
// Visibility is gated server-side by each contributor's opt-in flag; the
// frontend just renders whatever the API hands back.
const {
  contributors: wikiContributors,
  lastEditor:   wikiLastEditor,
  refresh:      refreshContributors,
} = useContributors(selectedSpace, selectedCategory, effectiveSlug)

// Re-fetch on space / category / slug change AND on every save (live mode
// autosave can write a new contributor row).
watch([selectedSpace, selectedCategory, effectiveSlug, isWikiMode], () => {
  if (isWikiMode.value && effectiveSlug.value) {
    refreshContributors()
  }
})

function onNavigateToAuthor(identity: string) {
  router.push(`/u/${encodeURIComponent(identity)}`)
}

const { activeTab, setTab } = useEditorTabs(route as any, router)
const editorTabRef = ref<InstanceType<typeof EditorTab> | null>(null)
const showRightRail = ref(false)

// Left rail is occupied by the NavigatorPanel whenever a live-mode space
// has the navigator toggled on. Other left-side rails (the pinned outline /
// meta rail) defer to it to avoid fighting for the same slot.
const hasLeftNavigator = computed(() => isLiveMode.value && navigatorOpen.value)
// Outline rail position (Left/Right) — settings dialog writes to STORAGE_KEYS.SIDEBAR_SIDE.
// Key name preserved for prefs continuity with prior versions (was the old EditorSidebar setting).
const outlineSide = ref<'left' | 'right'>(
  (localStorage.getItem(STORAGE_KEYS.SIDEBAR_SIDE) as 'left' | 'right') || 'right'
)
// Outline rail placement:
//   - 'inline'   — docked in the editor's column flow (shares editor space)
//   - 'floating' — overlay anchored to the editor body, dismissed by click/Escape
//   - 'pinned'   — window-chrome column beside the LeftAppRail, always visible
// Storage key preserved from the older EditorSidebar implementation so existing
// user prefs carry over.
const outlinePlacement = ref<'inline' | 'floating' | 'pinned'>(
  (() => {
    const raw = localStorage.getItem(STORAGE_KEYS.SIDEBAR_MODE)
    return raw === 'floating' || raw === 'pinned' ? raw : 'inline'
  })()
)

// Escape-to-close for the floating overlay. Only active while the overlay
// is open; otherwise we'd swallow Escape from other components.
function onFloatingOutlineEscape(e: KeyboardEvent) {
  if (e.key === 'Escape') showRightRail.value = false
}
watch([showRightRail, outlinePlacement], ([show, placement]) => {
  const shouldListen = show && placement === 'floating'
  document.removeEventListener('keydown', onFloatingOutlineEscape)
  if (shouldListen) document.addEventListener('keydown', onFloatingOutlineEscape)
})
onBeforeUnmount(() => document.removeEventListener('keydown', onFloatingOutlineEscape))

function toggleOutlineRail() {
  const next = applyChromeToggle(
    {
      outlineOpen: showRightRail.value,
      navigatorOpen: navigatorOpen.value,
      outlinePlacement: outlinePlacement.value,
      outlineSide: outlineSide.value,
      isLiveMode: isLiveMode.value,
    },
    'outline',
  )
  showRightRail.value = next.outlineOpen
  navigatorOpen.value = next.navigatorOpen
}

function toggleNavigator() {
  const next = applyChromeToggle(
    {
      outlineOpen: showRightRail.value,
      navigatorOpen: navigatorOpen.value,
      outlinePlacement: outlinePlacement.value,
      outlineSide: outlineSide.value,
      isLiveMode: isLiveMode.value,
    },
    'navigator',
  )
  showRightRail.value = next.outlineOpen
  navigatorOpen.value = next.navigatorOpen
}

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
// Non-reactive container so the template passes the Ref itself rather than the
// auto-unwrapped string (VersionsTab's useDiffMode binding needs the Ref).
const errorRef = { error } as const
const showPreview = ref(localStorage.getItem(STORAGE_KEYS.EDITOR_PREVIEW) === '1')
const previewLayout = ref<'split' | 'tab'>(
  (localStorage.getItem(STORAGE_KEYS.EDITOR_PREVIEW_LAYOUT) as 'split' | 'tab') || 'split'
)
const previewTabActive = ref<'editor' | 'preview'>('editor')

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

function setPreviewMode(m: PreviewMode) {
  if (previewMode.value === m) previewMode.value = 'browse'
  else previewMode.value = m
  if (previewMode.value !== 'block') closeImageEditor()
}

const {
  previewHtml, previewBlocks, previewStatus,
  schedulePreview, compilePreview,
  loadPersistentCache: loadPreviewCache,
  cleanup: cleanupPreview,
} = useEditorPreview(
  body, showPreview,
  paramSpace && paramCategory && paramSlug ? `${paramSpace}/${paramCategory}/${paramSlug}` : undefined,
)

const historyEntries = ref<VersionEntry[]>([])
const historyLoading = ref(false)

// Autosave cadence: user override (set via Settings) wins. Otherwise default
// per kind — live mode (notes, wiki) gets 500ms (the typing pause feels
// instantaneous), blog gets 2000ms (the draft → publish rhythm doesn't
// benefit from saving every keystroke).
// Writable ref so syncSettings() can update it when the user changes the
// preference in the Settings dialog (computed refs are read-only).
const autosaveIntervalMs = ref<number>(
  resolveAutosaveInterval(
    localStorage.getItem(STORAGE_KEYS.EDITOR_AUTOSAVE_INTERVAL),
    isLiveMode.value,
  ),
)
// When the user navigates between live-mode and blog-mode spaces, reset
// to the kind default — but only if they have not set an explicit override.
watch(isLiveMode, (live) => {
  if (localStorage.getItem(STORAGE_KEYS.EDITOR_AUTOSAVE_INTERVAL) === null) {
    autosaveIntervalMs.value = live ? 500 : 2000
  }
})

// Wiki pages are always-live: new wiki posts default to draft=false so the
// first save publishes immediately. For loaded posts the draft flag comes
// from the server. Blog mode keeps the existing draft-first behavior; notes
// hide the publish workflow entirely so the value is moot for them.
watch([isWikiMode, isNew], ([wiki, newPost]) => {
  if (wiki && newPost) draft.value = false
}, { immediate: true })
const draftAutosave = useDraftAutosave({
  title, body, tags, summary, draft, slug,
  selectedSpace, selectedCategory, isNew,
  editorView: es.editorView,
}, { intervalMs: autosaveIntervalMs })
const { pendingDraft, scheduleAutosave } = draftAutosave

// --- CodeMirror ---
const { editorRef, editorView, cursorPos, wordWrap, fontSize, lineNumbersOn, tabSize, showWhitespace, tabMovesFocus, vimMode, spellCheck, init: initCM, resetBaseline, setBody: setCmBody, destroy: destroyCM } = useCodemirror({
  body,
  onDocChanged() {
    scheduleAutosave()
    liveBackendAutosave.schedule()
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
  wikilinkSource,
  onWikilinkJump,
})

// Sync editorView into shared state
watch(editorView, (v) => { es.editorView.value = v })

// Per-space write permission — resolved sequentially in onMounted before
// initCM reads it, so the LSP enable decision is race-free on initial load.
// (initCM is one-shot per mount; no watcher needed for post-init updates.)
const canWriteSpace = ref(false)

// --- Media ---
const {
  allMedia, mediaLoading,
  handleMediaInsert, handleMediaFind, handleMediaChanged, loadMediaPanel,
} = useEditorMedia({ editorView })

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
  publishAt, visibility, sticky, parentCategory, parentSlug, license, cover,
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
  reloadHistory() {
    loadHistory()
    // Keep notes cache fresh after any save so [[ autocomplete sees the latest titles/slugs
    if (isLiveMode.value) notesCache.refresh(true)
    // Re-pull contributors — a save may have added the current user as a
    // new row (or refreshed last_seen / edit_count).
    if (isWikiMode.value && effectiveSlug.value) refreshContributors()
  },
})

// Live-mode backend autosave: in notes/wiki the user can't click "Save draft"
// (the button is suppressed) so we debounce a backend save here. Uses the
// same intervalMs as the local-draft autosave so the two cadences stay in
// sync. Blog mode keeps the explicit Save/Publish workflow — the gate
// inside useLiveBackendAutosave short-circuits before any fire.
const liveBackendAutosave = useLiveBackendAutosave({
  isLiveMode,
  isDirty,
  saving,
  postStatus,
  saveDraft,
  updatePublished,
  intervalMs: autosaveIntervalMs,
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
  const hasTrailingBlank = fromEnd + 1 < lines.length && lines[fromEnd + 1]!.trim() === ''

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
    while (toIdx > 0 && lines[toIdx]!.match(/^\s/) && !lines[toIdx]!.match(/^\S/)) {
      toIdx--
    }
  } else {
    // Scan forwards to find the block end
    let endIdx = toIdx
    while (endIdx + 1 < lines.length && lines[endIdx + 1]!.match(/^\s+\S/)) {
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

  lines.splice(insertIdx, 0, movedLine!)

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

// --- Derived state ---
const saveStateForRail = computed<'saved' | 'dirty' | 'error'>(() => {
  if (error.value) return 'error'
  if (isDirty.value) return 'dirty'
  return 'saved'
})

// Cursor line number (1-based) for outline panel
// cursorPos is a {line, col, selected} object from useCodemirror — the line
// number is right there. The previous version passed the whole object into
// doc.lineAt() (which expects a numeric position) so it always threw and the
// fallback pinned cursorLine to 1, freezing the outline's active item on the
// first heading.
const cursorLine = computed(() => cursorPos.value?.line ?? 1)

function handleJumpToLine(line: number) {
  const view = editorView.value
  if (!view) return
  const targetLine = view.state.doc.line(line)
  // Move the cursor without CM's instant scroll, then smooth-scroll the
  // editor's scroll container to the target's vertical position. We do
  // this manually instead of relying on a global `scroll-behavior: smooth`
  // so autocomplete/search/etc. retain their instant-scroll feel.
  view.dispatch({ selection: { anchor: targetLine.from } })
  view.focus()
  const coords = view.coordsAtPos(targetLine.from)
  if (coords) {
    const scroller = view.scrollDOM
    const scrollerRect = scroller.getBoundingClientRect()
    // Place the target line ~60px below the scroller's top edge so it's
    // visually settled rather than hugging the top.
    const targetTop = scroller.scrollTop + (coords.top - scrollerRect.top) - 60
    scroller.scrollTo({ top: Math.max(0, targetTop), behavior: 'smooth' })
  }
}

const formattedLastSaved = computed(() => {
  if (!lastSavedAt.value) return ''
  return `saved ${formatRelative(new Date(lastSavedAt.value).toISOString())}`
})

const wordCount = computed(() => countWords(body.value || ''))

const attachmentsCount = computed(() => {
  const refs = new Set<string>()
  const re = /#media\("([^"]+)"\)/g
  let m
  while ((m = re.exec(body.value || '')) !== null) refs.add(m[1]!)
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

/**
 * Triggered from the Note info section in EditorMetaRail (notes mode only).
 * Uses a simple prompt for Phase 5C — a dedicated rename dialog is planned.
 */
function handleRenameSlugFromRail() {
  const newSlug = window.prompt(t('pages.editorPage.renameSlugPrompt'), slug.value)
  if (newSlug && newSlug !== slug.value) {
    handleSlugRename(newSlug)
  }
}

// Load media/history when switching tabs
watch(activeTab, (tab) => {
  if (tab === 'attachments') loadMediaPanel()
  if (tab === 'versions') loadHistory()
})

function handleDuplicate() {
  // TODO: implement post duplication
  console.warn('Duplicate not yet implemented')
}

async function confirmDelete() {
  if (window.confirm(t('pages.editorPage.deleteConfirm'))) {
    handleDelete()
  }
}

// --- Dialogs (from ··· menu) ---
const openDialog = ref<'publish' | 'license' | 'cover' | null>(null)

// --- Quick settings popover (left rail gear button) ---
const quickSettingsOpen = ref(false)
const quickSettingsAnchor = ref<{ top: number; left: number }>({ top: 0, left: 0 })
function toggleQuickSettings(e: MouseEvent) {
  if (quickSettingsOpen.value) {
    quickSettingsOpen.value = false
    return
  }
  const rect = (e.currentTarget as HTMLElement).getBoundingClientRect()
  quickSettingsAnchor.value = { top: rect.top, left: rect.right + 8 }
  quickSettingsOpen.value = true
}

// Publish/Schedule confirmation modal — gate the deliberate action behind a
// "review what you're committing to" step. Cancel/Escape dismisses without
// affecting state; confirm calls the real publish() / schedule().
const publishConfirmMode = ref<null | 'publish' | 'schedule'>(null)
function requestPublish() { publishConfirmMode.value = 'publish' }
function requestSchedule() { publishConfirmMode.value = 'schedule' }
function confirmPublish() {
  const mode = publishConfirmMode.value
  publishConfirmMode.value = null
  if (mode === 'publish') publish()
  else if (mode === 'schedule') schedule()
}
function cancelPublish() { publishConfirmMode.value = null }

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
  if (!showPreview.value) return false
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
  wordWrap.value = localStorage.getItem(STORAGE_KEYS.EDITOR_WORDWRAP) === '1'
  fontSize.value = parseInt(localStorage.getItem(STORAGE_KEYS.EDITOR_FONTSIZE) ?? '13', 10)
  lineNumbersOn.value = localStorage.getItem(STORAGE_KEYS.EDITOR_LINE_NUMBERS) !== '0'
  tabSize.value = parseInt(localStorage.getItem(STORAGE_KEYS.EDITOR_TAB_SIZE) ?? '4', 10)
  showWhitespace.value = localStorage.getItem(STORAGE_KEYS.EDITOR_SHOW_WHITESPACE) === '1'
  tabMovesFocus.value = localStorage.getItem(STORAGE_KEYS.EDITOR_TAB_MOVES_FOCUS) === '1'
  vimMode.value = localStorage.getItem(STORAGE_KEYS.EDITOR_VIM_MODE) === '1'
  spellCheck.value = localStorage.getItem(STORAGE_KEYS.EDITOR_SPELL_CHECK) === '1'
  autosaveIntervalMs.value = parseInt(localStorage.getItem(STORAGE_KEYS.EDITOR_AUTOSAVE_INTERVAL) ?? '2000', 10)
  outlineSide.value = (localStorage.getItem(STORAGE_KEYS.SIDEBAR_SIDE) as 'left' | 'right') || 'right'
  const placementRaw = localStorage.getItem(STORAGE_KEYS.SIDEBAR_MODE)
  outlinePlacement.value = placementRaw === 'floating' || placementRaw === 'pinned' ? placementRaw : 'inline'
}

// Subscribe once for the page's lifetime: any editor-preference change —
// from the quick popover or the full /settings/editor page — re-syncs the
// CodeMirror-facing refs above from localStorage. Same-tab only (matches
// the prior dialog-driven @change behavior; a change from another tab is
// not observed).
const { onChange: onEditorPrefsChange } = useEditorPrefs()
const unsubscribeEditorPrefsChange = onEditorPrefsChange(syncSettings)
onBeforeUnmount(unsubscribeEditorPrefsChange)

const splitZoneRef = ref<HTMLElement | null>(null)
const { ratio: splitRatio, locked: splitLocked, dragging: splitDragging, startDrag: startSplitDrag, resetRatio: resetSplitRatio, toggleLock: toggleSplitLock } = useResizableSplit(editorView)

// --- Keyboard shortcuts ---
useEditorKeybindings({
  isEditing, isDirty, postStatus,
  showPreview, focusMode,
  saveDraft, updatePublished,
})

// ── Daily note / 404 → new-post helpers ─────────────────────────────────────

/**
 * Returns true when the API error looks like a 404 "not found" response.
 * The Sakka API throws `new Error(body.error)` — we match on the message.
 */
function isNotFoundError(e: unknown): boolean {
  if (!(e instanceof Error)) return false
  const msg = e.message.toLowerCase()
  return msg.includes('not found') || msg.includes('404')
}

/**
 * Retrieve the template body stored by NavigatorPanel/CommandPalette before
 * routing to a new note, and clear it.
 */
function consumeTemplateBody(space: string, category: string, sl: string): string {
  const key = `sakka:template-body:${space}/${category}/${sl}`
  const value = sessionStorage.getItem(key) ?? ''
  if (value) sessionStorage.removeItem(key)
  return value
}

/**
 * Enter "new note" mode for a slug that doesn't exist yet.
 * - Infers the title from the slug (date title for daily notes, else the slug itself).
 * - Applies a template body if one was stored in sessionStorage by the picker.
 * - Resets the editor state so the user sees a fresh blank (or templated) note.
 */
function enterNewNoteMode(space: string, category: string, sl: string) {
  const templateBody = consumeTemplateBody(space, category, sl)

  selectedSpace.value = space
  selectedCategory.value = category
  // Keep slug ref set so effectiveSlug = sl (manual slug)
  slug.value = ''
  customSlug.value = sl
  slugManuallyEdited.value = true
  isNew.value = true

  // Infer title
  if (isDailyNoteSlug(sl) && category === 'daily') {
    title.value = formatDateTitle(sl) ?? sl
  } else {
    title.value = sl
  }

  // Apply template body or the default Typst import header
  const resolvedBody = templateBody || defaultBody
  body.value = resolvedBody
  setCmBody(resolvedBody)

  postModified.value = null
  error.value = ''
  takeSnapshot()
}

/**
 * Ensure the 'daily' category exists in the given space before creating a
 * new daily note. Silently ignores errors (race condition — category already
 * created by another concurrent request is fine).
 */
async function ensureDailyCategoryExists(space: string) {
  const exists = categories.value.some(c => c.slug === 'daily')
  if (exists) return
  try {
    await createCategory(space, { name: 'Daily' })
    categories.value = await listCategories(space)
  } catch {
    // Either already exists or failed — let the save surface any real error
  }
}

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
      try {
        const post = await getPost(paramSpace, paramCategory, paramSlug)
        loadPost(post, paramSlug)
        postModified.value = post.modified ?? null
        draftAutosave.setServerHash(post.title, post.body)
        takeSnapshot()
      } catch (fetchErr: unknown) {
        if (isNotFoundError(fetchErr)) {
          // Note doesn't exist yet — enter new-post mode with the slug pre-filled.
          // For daily notes, also ensure the 'daily' category exists.
          if (paramCategory === 'daily') {
            await ensureDailyCategoryExists(paramSpace)
          }
          enterNewNoteMode(paramSpace, paramCategory, paramSlug)
        } else {
          throw fetchErr  // Re-throw non-404 errors to the outer catch
        }
      }
    }

    draftAutosave.loadDraft()
    if (isNew.value) takeSnapshot()
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to load')
  } finally {
    const settings = await settingsPromise
    // Surface site config to the editor state so license resolution can walk
    // the post -> space -> site chain (used by PublishConfirmModal + LicenseBlock).
    es.siteConfig.value = settings?.config ?? null
    loading.value = false
    await nextTick()

    // Resolve per-space write permission sequentially so initCM reads the
    // correct value. The { immediate: true } watcher approach was a race:
    // the permission fetch ran concurrently with the settings fetch, so
    // initCM could read canWriteSpace.value === false even for an author.
    canWriteSpace.value = false
    if (selectedSpace.value) {
      try { canWriteSpace.value = (await getMySpacePermission(selectedSpace.value)).can_write }
      catch { canWriteSpace.value = false }
    }

    await initCM({
      // Enable the Typst LSP only when (a) the instance setting is on and
      // (b) the current user can write the post's space. Non-writers fall back
      // to local Typst autocomplete without firing a futile ticket request.
      enabled: (settings?.config.editor?.tinymist_lsp ?? false) && canWriteSpace.value,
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

// Route-change reload — when the user navigates to a different note within
// the SAME EditorPage mount (e.g. clicking a NavigatorPanel row or Cmd-clicking
// a [[wikilink]]), Vue Router reuses this component and onMounted does NOT
// re-fire. We need to manually re-load the post and refresh the editor body.
watch(
  () => [route.params.space, route.params.category, route.params.slug] as const,
  async ([s, c, sl]) => {
    if (typeof s !== 'string' || typeof c !== 'string' || typeof sl !== 'string') return
    // Skip if route is already loaded (avoid double-load on initial onMounted)
    if (s === selectedSpace.value && c === selectedCategory.value && sl === slug.value) return
    try {
      selectedSpace.value = s
      selectedCategory.value = c
      slug.value = sl
      const post = await getPost(s, c, sl)
      loadPost(post, sl)
      postModified.value = post.modified ?? null
      draftAutosave.setServerHash(post.title, post.body)
      setCmBody(post.body)
      takeSnapshot()
      error.value = ''
    } catch (e: unknown) {
      if (isNotFoundError(e)) {
        // Note doesn't exist yet — gracefully enter new-post mode.
        if (c === 'daily') {
          await ensureDailyCategoryExists(s)
        }
        enterNewNoteMode(s, c, sl)
      } else {
        error.value = toErrorMessage(e, 'Failed to load')
      }
    }
  },
)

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
  destroyCM()
  es.editorView.value = null
  cleanupPreview()
  draftAutosave.cleanup()
  resetState()
})

// Autosave on frontmatter changes. Local draft (localStorage) plus the
// live-mode backend autosave both ride the same debounce — typing a title
// or editing tags should flush to the backend in live mode, not just the
// body changes.
watch([title, selectedSpace, selectedCategory, date, tags, draft, summary, customSlug, slugEditing, publishAt, visibility, sticky, license, cover, parentCategory, parentSlug], () => {
  if (!ready) return
  scheduleAutosave()
  liveBackendAutosave.schedule()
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
  <!-- Full-viewport wrapper — EditorPage owns its own chrome (no bundle sidebar).
       Layout: TopBar (full width) + middle row (rails + main col + right outline) +
       StatusBar (full width). TopBar and StatusBar are root-level siblings so they
       span the full viewport, with the outline side rails confined to the middle row. -->
  <div class="h-screen flex flex-col overflow-hidden bg-[#fbfaf6]">

    <!-- Top bar (full viewport width — sits above the side rails) -->
    <TopBar
      :space="selectedSpace"
      :category="selectedCategory"
      :slug="slug"
      :saved-at="formattedLastSaved"
      @navigate="q => router.push({ path: backTarget, query: q })"
      @navigate-space="isLiveMode ? router.push(`/write/${selectedSpace}`) : router.push({ path: backTarget, query: { space: selectedSpace } })"
    />

    <!-- Middle row: side rails + main column. -->
    <div class="flex-1 flex overflow-hidden min-h-0">

    <!-- Left app rail -->
    <LeftAppRail
      :save-state="saveStateForRail"
      :show-preview="showPreview"
      :show-rail="showRightRail"
      :focus-mode-available="activeTab === 'editor'"
      :user-initial="userInitial"
      :show-navigator="isLiveMode"
      :navigator-open="navigatorOpen"
      @go-back="goBack"
      @force-save="forceSave"
      @toggle-preview="showPreview = !showPreview"
      @toggle-rail="toggleOutlineRail"
      @toggle-navigator="toggleNavigator"
      @enter-focus="enterFocus('editor')"
      @open-prefs="toggleQuickSettings"
      @open-avatar-menu="router.push('/profile')"
    />

    <!-- NavigatorPanel (notes/wiki mode, left side, pinned).
         In live-mode (notes or wiki) with navigator open, the navigator takes
         the pinned-left slot. The outline/meta-rail will use the right side
         to avoid conflict. -->
    <EditorSidebar
      :open="hasLeftNavigator && !focusMode"
      placement="pinned"
      side="left"
      :width="240"
    >
      <NavigatorPanel
        :space-slug="selectedSpace"
        :current-slug="effectiveSlug"
        :search-query="navigatorSearch"
        :mode="isWikiMode ? 'tree' : 'flat'"
      />
    </EditorSidebar>

    <!-- Pinned outline / meta rail (left side, window chrome).
         Live mode (notes/wiki) swaps OutlinePanel for EditorMetaRail's stacked
         sections. When the left-side navigator is open, skip this rail to
         avoid fighting the NavigatorPanel for the same slot. -->
    <EditorSidebar
      :open="showRightRail && !focusMode && outlinePlacement === 'pinned' && outlineSide === 'left' && !hasLeftNavigator"
      placement="pinned"
      side="left"
      :width="240"
    >
      <EditorMetaRail
        v-if="isLiveMode"
        :body="body"
        :space-slug="selectedSpace"
        :post-slug="effectiveSlug"
        :cursor-line="cursorLine"
        :license="license"
        :default-license="es.siteConfig.value?.default_license ?? null"
        :slug-map="slugInfoMap"
        @navigate="onMetaRailNavigate"
        @rename-slug="handleRenameSlugFromRail"
        @change-license="openDialog = 'license'"
        @delete="confirmDelete"
      />
      <OutlinePanel
        v-else
        side="left"
        :body="body"
        :cursor-line="cursorLine"
        @jump-to-line="handleJumpToLine"
      />
    </EditorSidebar>

    <!-- Main column: just the editor body. TopBar/StatusBar moved out to
         root level so they extend full viewport width. -->
    <div class="flex-1 flex flex-col overflow-hidden min-w-0">

  <!-- Loading -->
  <template v-if="loading">
    <div class="px-8 py-5 bg-white border-b border-gray-200 shrink-0">
      <h1 class="text-xl font-semibold text-gray-900">{{ t('pages.editorPage.loading') }}</h1>
    </div>
    <div class="flex-1 flex items-center justify-center">
      <span class="text-sm text-gray-400">{{ t('pages.editorPage.loadingPost') }}</span>
    </div>
  </template>

  <!-- Editor -->
  <div v-else class="flex-1 flex flex-col overflow-hidden relative">
    <!-- Manuscript / Note / Wiki head — switches on space.space_type -->
    <NoteHead
      v-if="isNotesMode"
      :title="title"
      :tags="tags"
      :body="body"
      :updated-at="noteUpdatedAt"
      @update:title="title = $event"
      @update:tags="tags = $event"
      @navigate-to-tag="onNavigateToTag"
    />
    <WikiPageHead
      v-else-if="isWikiMode"
      :title="title"
      :tags="tags"
      :body="body"
      :updated-at="noteUpdatedAt"
      :breadcrumbs="breadcrumbsForCurrent"
      :edited-by="wikiLastEditor ? { username: wikiLastEditor.identity, displayName: wikiLastEditor.display_name } : null"
      :contributors="wikiContributors.map(c => ({ username: c.identity, displayName: c.display_name }))"
      @update:title="title = $event"
      @update:tags="tags = $event"
      @navigate-to-tag="onNavigateToTag"
      @navigate-to-crumb="onNavigateToCrumb"
      @navigate-to-author="onNavigateToAuthor"
    />
    <ManuscriptHead
      v-else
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

    <!-- Tab strip — Save/Publish actions hidden in live mode (notes + wiki are
         always-live; autosave handles persistence). Blog keeps the explicit
         Save draft / Publish controls. -->
    <EditorTabStrip
      :active-tab="activeTab"
      :attachments-count="attachmentsCount"
      :versions-count="historyEntries.length"
      :can-save="canSave"
      :is-dirty="isDirty"
      :saving="saving"
      :post-status="postStatus"
      :has-scheduled-date="hasScheduledDate"
      :show-save-actions="isBlogMode"
      @change-tab="setTab"
      @save-draft="saveDraft"
      @update="updatePublished"
      @publish="requestPublish"
      @schedule="requestSchedule"
    />

    <!-- Editor tab content — v-show (not v-if) keeps CodeMirror's DOM mounted
         across tab switches; otherwise the EditorView loses its parent node and
         the editor area renders empty when you come back. -->
    <div v-show="activeTab === 'editor'" class="flex-1 flex flex-col overflow-hidden min-h-0">

    <!-- EditorTab: TypstToolbar + floating SelectionFormatBar + SlashCommandPopover -->
    <EditorTab
      ref="editorTabRef"
      :show-preview="showPreview"
      :focused="!!focusMode"
      @insert-snippet="handleInsertSnippet"
      @selection-format="handleSelectionFormat"
    >
      <template #editor-pane></template>
      <template #preview-pane></template>
    </EditorTab>

    <!-- Error -->
    <div v-if="error" class="px-6 py-2 bg-red-50 text-red-700 text-sm border-b border-red-200 flex items-center gap-2 shrink-0">
      {{ error }}
      <button class="ml-auto text-red-400 hover:text-red-600 bg-transparent border-none cursor-pointer text-xs" @click="error = ''">{{ t('pages.editorPage.dismiss') }}</button>
    </div>

    <!-- Draft recovery banner -->
    <div v-if="pendingDraft" class="px-4 py-2 bg-amber-50 border-b border-amber-200 flex items-center gap-2 shrink-0">
      <div class="i-carbon-warning-alt text-amber-500 text-base shrink-0"></div>
      <span class="text-xs text-amber-800">
        {{ t('pages.editorPage.draftRecoveryMsg', { time: formatRelative(new Date(pendingDraft.timestamp).toISOString()) }) }}
      </span>
      <div class="flex-1"></div>
      <button
        class="px-2.5 py-1 text-xs rounded-md bg-amber-500 text-white hover:bg-amber-600 border-none cursor-pointer transition-colors"
        @click="draftAutosave.restoreDraft"
      >
        {{ t('pages.editorPage.restoreDraft') }}
      </button>
      <button
        class="px-2.5 py-1 text-xs rounded-md border border-amber-300 text-amber-700 bg-white hover:bg-amber-50 cursor-pointer transition-colors"
        @click="draftAutosave.discardDraft"
      >
        {{ t('pages.editorPage.discard') }}
      </button>
    </div>



    <!-- Focus mode tab bar -->
    <div v-if="focusMode" class="flex items-center bg-white border-b border-gray-200 shrink-0 px-3">
      <button
        class="px-4 py-1.5 text-xs border-b-2 bg-transparent border-none cursor-pointer transition-colors"
        :class="focusMode === 'editor'
          ? 'border-b-admin-accent text-admin-accent font-medium'
          : 'border-b-transparent text-gray-400 hover:text-gray-600'"
        @click="focusMode = 'editor'"
      >
        {{ t('pages.editorPage.tabEditor') }}
      </button>
      <button
        class="px-4 py-1.5 text-xs border-b-2 bg-transparent border-none cursor-pointer transition-colors"
        :class="focusMode === 'preview'
          ? 'border-b-admin-accent text-admin-accent font-medium'
          : 'border-b-transparent text-gray-400 hover:text-gray-600'"
        @click="focusMode = 'preview'; compilePreview()"
      >
        {{ t('pages.editorPage.tabPreview') }}
      </button>
      <div class="flex-1"></div>
      <button
        class="text-xs text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer px-2 py-1 rounded hover:bg-gray-100 transition-colors flex items-center gap-1"
        :title="t('pages.editorPage.exitFocusModeTitle')"
        @click="exitFocus"
      >
        <div class="i-carbon-minimize text-sm"></div>
        {{ t('pages.editorPage.exitFocus') }}
      </button>
    </div>

    <!-- Tab mode tab bar (not focus mode — header/format bar stay visible) -->
    <div v-if="showPreview && previewLayout === 'tab' && !focusMode" class="flex items-center bg-white border-b border-gray-200 shrink-0 px-3">
      <button
        class="px-4 py-1.5 text-xs border-b-2 bg-transparent border-none cursor-pointer transition-colors"
        :class="previewTabActive === 'editor'
          ? 'border-b-admin-accent text-admin-accent font-medium'
          : 'border-b-transparent text-gray-400 hover:text-gray-600'"
        @click="previewTabActive = 'editor'"
      >
        {{ t('pages.editorPage.tabEditor') }}
      </button>
      <button
        class="px-4 py-1.5 text-xs border-b-2 bg-transparent border-none cursor-pointer transition-colors"
        :class="previewTabActive === 'preview'
          ? 'border-b-admin-accent text-admin-accent font-medium'
          : 'border-b-transparent text-gray-400 hover:text-gray-600'"
        @click="previewTabActive = 'preview'; compilePreview()"
      >
        {{ t('pages.editorPage.tabPreview') }}
      </button>
    </div>

    <!-- Editor + Panels -->
    <div class="flex-1 flex overflow-hidden relative">
      <!-- Outline rail / meta rail (left position, inline mode) -->
      <EditorSidebar
        :open="showRightRail && !focusMode && outlinePlacement === 'inline' && outlineSide === 'left'"
        placement="inline"
        side="left"
        :width="240"
      >
        <EditorMetaRail
          v-if="isLiveMode"
          :body="body"
          :space-slug="selectedSpace"
          :post-slug="effectiveSlug"
          :cursor-line="cursorLine"
          :slug-map="slugInfoMap"
          @navigate="onMetaRailNavigate"
        />
        <OutlinePanel
          v-else
          side="left"
          :body="body"
          :cursor-line="cursorLine"
          @jump-to-line="handleJumpToLine"
        />
      </EditorSidebar>

      <!-- Split zone: editor + handle + preview (excludes sidebar for ratio math) -->
      <div ref="splitZoneRef" class="flex-1 flex overflow-hidden min-w-0">
        <!-- Editor pane -->
        <div
          class="overflow-hidden relative min-w-0"
          :class="[
            focusMode === 'preview' ? 'hidden' : '',
            showPreview && previewLayout === 'tab' && !focusMode && previewTabActive !== 'editor' ? 'hidden' : '',
          ]"
          :style="showPreview && previewLayout === 'split' && !focusMode ? { flex: splitRatio + ' 1 0%', overflow: 'hidden' } : { flex: 1 }"
          @dragenter="onEditorDragEnter"
          @dragleave="onEditorDragLeave"
          @dragover="onEditorDragOver"
          @drop="onEditorDrop"
        >
          <div ref="editorRef" class="w-full h-full" :class="splitDragging ? 'pointer-events-none' : ''"></div>
          <div
            v-if="draggingFile"
            class="absolute inset-0 bg-admin-accent-soft border-2 border-dashed border-admin-accent rounded-lg flex items-center justify-center z-10 pointer-events-none"
          >
            <span class="text-admin-accent font-medium text-sm bg-white/90 px-4 py-2 rounded-lg shadow-sm">
              {{ t('pages.editorPage.dropToUpload') }}
            </span>
          </div>
        </div>

        <!-- Drag handle (only in normal split mode) -->
        <div
          v-if="showPreview && previewLayout === 'split' && !focusMode"
          class="w-1.5 shrink-0 relative group flex items-center justify-center"
          :class="splitLocked
            ? 'cursor-default bg-gray-100'
            : splitDragging ? 'cursor-col-resize bg-admin-accent' : 'cursor-col-resize bg-gray-200 hover:bg-admin-accent'"
          style="transition: background-color 0.15s"
          @mousedown="!splitLocked && splitZoneRef && startSplitDrag($event, splitZoneRef)"
          @dblclick="splitLocked ? undefined : resetSplitRatio()"
          :title="splitLocked ? t('pages.editorPage.splitLocked') : t('pages.editorPage.splitDragHint')"
        >
          <div
            v-if="!splitLocked"
            class="absolute w-5 h-5 rounded-full border-2 flex items-center justify-center z-10 transition-colors"
            :class="splitDragging
              ? 'bg-admin-accent border-admin-accent text-admin-accent-fg'
              : 'bg-white border-gray-300 text-gray-400 group-hover:border-admin-accent group-hover:text-admin-accent'"
          >
            <div class="i-carbon-draggable text-[10px]"></div>
          </div>
        </div>

        <!-- Preview pane (split, tab, or focus:preview) -->
        <div
          v-if="previewVisible"
          class="bg-white flex flex-col min-w-0 relative"
          :style="previewIsFullWidth ? { flex: 1 } : { flex: (100 - splitRatio) + ' 1 0%' }"
        >
          <!-- Preview header (only in split mode) -->
          <div v-if="previewLayout === 'split' && !focusMode" class="px-3 py-1.5 border-b border-gray-100 text-xs text-gray-400 flex items-center gap-2 shrink-0">
            {{ t('pages.editorPage.preview') }}
            <span v-if="previewStatus === 'compiling'" class="text-amber-500">{{ t('pages.editorPage.compiling') }}</span>
            <span v-else-if="previewStatus === 'error'" class="text-red-500">{{ t('pages.editorPage.previewError') }}</span>
            <div class="flex-1"></div>
            <!-- Preview mode toggles: hand (grab-scroll) and edit (image editing) -->
            <button
              class="bg-transparent border-none cursor-pointer px-1.5 py-0.5 rounded transition-colors flex items-center gap-1"
              :class="previewMode === 'pan' ? 'text-admin-accent bg-admin-accent-soft' : 'text-gray-300 hover:text-gray-500 hover:bg-gray-100'"
              :title="previewMode === 'pan' ? t('pages.editorPage.exitPanMode') : t('pages.editorPage.panMode')"
              @click="setPreviewMode('pan')"
            >
              <div class="i-carbon-touch-1 text-base"></div>
            </button>
            <button
              class="bg-transparent border-none cursor-pointer px-1.5 py-0.5 rounded transition-colors flex items-center gap-1"
              :class="previewMode === 'block' ? 'text-admin-accent bg-admin-accent-soft' : 'text-gray-300 hover:text-gray-500 hover:bg-gray-100'"
              :title="previewMode === 'block' ? t('pages.editorPage.exitBlockEditing') : t('pages.editorPage.blockMode')"
              @click="setPreviewMode('block')"
            >
              <div class="i-sakka-block-grab text-base"></div>
            </button>
            <button
              class="bg-transparent border-none cursor-pointer p-0.5 rounded hover:bg-gray-100 transition-colors"
              :class="splitLocked ? 'text-amber-400 hover:text-amber-500' : 'text-gray-300 hover:text-gray-500'"
              :title="splitLocked ? t('pages.editorPage.unlockSplit') : t('pages.editorPage.lockSplit')"
              @click="toggleSplitLock"
            >
              <div :class="splitLocked ? 'i-carbon-locked' : 'i-carbon-unlocked'" class="text-sm"></div>
            </button>
            <button
              class="text-gray-300 hover:text-gray-500 bg-transparent border-none cursor-pointer p-0.5 rounded hover:bg-gray-100 transition-colors"
              :title="t('pages.editorPage.focusPreview')"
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
            :slug-info="slugInfoMap"
            :space-slug="selectedSpace"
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

      <!-- Outline rail / meta rail (right position, inline mode) -->
      <EditorSidebar
        :open="showRightRail && !focusMode && outlinePlacement === 'inline' && outlineSide === 'right'"
        placement="inline"
        side="right"
        :width="240"
      >
        <EditorMetaRail
          v-if="isLiveMode"
          :body="body"
          :space-slug="selectedSpace"
          :post-slug="effectiveSlug"
          :cursor-line="cursorLine"
          :slug-map="slugInfoMap"
          @navigate="onMetaRailNavigate"
        />
        <OutlinePanel
          v-else
          side="right"
          :body="body"
          :cursor-line="cursorLine"
          @jump-to-line="handleJumpToLine"
        />
      </EditorSidebar>
    </div>

    <!-- Settings dialogs (from ··· menu) -->
    <EditorDialog v-if="openDialog === 'publish'" :title="t('pages.editorPage.publishSettingsTitle')" @close="openDialog = null">
      <PublishingBlock zone="panel" />
    </EditorDialog>

    <EditorDialog v-if="openDialog === 'license'" :title="t('pages.editorPage.licenseTitle')" @close="openDialog = null">
      <LicenseBlock zone="panel" />
    </EditorDialog>

    <EditorDialog v-if="openDialog === 'cover'" :title="t('pages.editorPage.coverImageTitle')" @close="openDialog = null">
      <CoverBlock zone="panel" />
    </EditorDialog>

    <QuickSettingsPopover
      v-if="quickSettingsOpen"
      :top="quickSettingsAnchor.top"
      :left="quickSettingsAnchor.left"
      @close="quickSettingsOpen = false"
    />

    </div><!-- end v-show editor tab content -->
    <AttachmentsTab
      v-if="activeTab === 'attachments'"
      :body="body"
      :space="selectedSpace"
      :media-items="allMedia"
      :loading="mediaLoading"
      @insert-at-cursor="handleMediaInsert"
      @find-in-post="handleMediaFind"
      @media-changed="handleMediaChanged"
    />
    <VersionsTab
      v-if="activeTab === 'versions'"
      :entries="historyEntries"
      :loading="historyLoading"
      :editor-view="editorView"
      :error="errorRef.error"
    />
    <SettingsTab
      v-if="activeTab === 'settings'"
      @rename-slug="handleSlugRename"
      @delete="handleDelete"
    />

    <!-- Publish/Schedule confirmation modal — available from any tab.
         Notes-mode bypasses the publish flow entirely. -->
    <PublishConfirmModal
      v-if="publishConfirmMode && isBlogMode"
      :mode="publishConfirmMode"
      :title="title"
      :space="selectedSpace"
      :category="selectedCategory"
      :slug="slug"
      :visibility="visibility"
      :license="license"
      :cover="cover"
      :publish-at="publishAt"
      :tags="tags"
      :summary="summary"
      :word-count="wordCount"
      @confirm="confirmPublish"
      @cancel="cancelPublish"
    />

  </div><!-- end v-else editor outer -->
    </div><!-- end main column -->

    <!-- Pinned outline / meta rail (right side, window chrome).
         A true side rail in the middle row, symmetric with pinned-LEFT.
         Live mode swaps OutlinePanel for EditorMetaRail's stacked sections.
         Gated on activeTab === 'editor' and !loading so it only renders
         alongside the editor body — same scope as the old in-content placement. -->
    <EditorSidebar
      :open="!loading && activeTab === 'editor' && showRightRail && !focusMode && outlinePlacement === 'pinned' && outlineSide === 'right'"
      placement="pinned"
      side="right"
      :width="240"
    >
      <EditorMetaRail
        v-if="isLiveMode"
        :body="body"
        :space-slug="selectedSpace"
        :post-slug="effectiveSlug"
        :cursor-line="cursorLine"
        :license="license"
        :default-license="es.siteConfig.value?.default_license ?? null"
        :slug-map="slugInfoMap"
        @navigate="onMetaRailNavigate"
        @rename-slug="handleRenameSlugFromRail"
        @change-license="openDialog = 'license'"
        @delete="confirmDelete"
      />
      <OutlinePanel
        v-else
        side="right"
        :body="body"
        :cursor-line="cursorLine"
        @jump-to-line="handleJumpToLine"
      />
    </EditorSidebar>

    <!-- Floating outline (overlays content, VS Code-style). Teleported to body
         so tree placement doesn't affect rendering; still gated to editor tab. -->
    <EditorSidebar
      :open="!loading && activeTab === 'editor' && showRightRail && !focusMode && outlinePlacement === 'floating'"
      placement="floating"
      :side="outlineSide"
      :width="240"
      @close="showRightRail = false"
    >
      <EditorMetaRail
        v-if="isLiveMode"
        :body="body"
        :space-slug="selectedSpace"
        :post-slug="effectiveSlug"
        :cursor-line="cursorLine"
        :license="license"
        :default-license="es.siteConfig.value?.default_license ?? null"
        :slug-map="slugInfoMap"
        @navigate="onMetaRailNavigate"
        @rename-slug="handleRenameSlugFromRail"
        @change-license="openDialog = 'license'"
        @delete="confirmDelete"
      />
      <OutlinePanel
        v-else
        :side="outlineSide"
        :body="body"
        :cursor-line="cursorLine"
        @jump-to-line="handleJumpToLine"
      />
    </EditorSidebar>

    </div><!-- end middle row -->

    <!-- Status bar (full viewport width — sits below the side rails).
         Same gating as before (editor tab, not loading). -->
    <EditorStatusBar
      v-if="!loading && activeTab === 'editor'"
      :save-status="saveStatus"
      :is-dirty="isDirty"
      :cursor="cursorPos"
      :last-saved-at="lastSavedAt"
    />
  </div><!-- end root flex-col -->
</template>

<style>
/* Floating sidebar CSS lives in EditorSidebar.vue (migrated from here). */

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
