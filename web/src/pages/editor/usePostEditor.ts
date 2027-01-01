import { ref, computed, watch, onMounted, onBeforeUnmount, nextTick } from 'vue'
import { useRoute, useRouter, onBeforeRouteLeave, onBeforeRouteUpdate } from 'vue-router'
import { readEditorForm, storedForm, type EditorForm } from '@/editor/editor-form'
import {
  getPost, listSpaces, listCategories, listTags,
  getPostHistory, getSettings, createCategory,
  getMySpacePermission,
} from '@/api/client'
import { destinationCategories } from '@/api/categories'
import { isDailyNoteSlug, formatDateTitle } from '@/utils/daily-note'
import { createsMissingNote, forgetMissingNote } from '@/utils/note-paths'
import type { VersionEntry } from '@/api/types'
import { toErrorMessage } from '@/utils/error'
import { useLocale } from '@/composables/useLocale'
import { useUiDates } from '@/composables/useUiDates'
import { useI18n } from 'vue-i18n'
import { useEditorState } from '@/composables/useEditorState'
import { useFormSnapshot } from '@/composables/useFormSnapshot'
import { useEditorPreview } from '@/composables/useEditorPreview'
import { useEditorPreviewLayout } from '@/composables/useEditorPreviewLayout'
import { useEditorPrefs } from '@/composables/useEditorPrefs'
import { useDraftAutosave } from '@/composables/useDraftAutosave'
import { useLiveBackendAutosave } from '@/composables/useLiveBackendAutosave'
import { useMediaDragDrop } from '@/composables/useMediaDragDrop'
import { useCodemirror } from '@/composables/useCodemirror'
import { postDocumentPath } from '@/editor/lspClient'
import { useEditorSave } from '@/composables/useEditorSave'
import { useEditorKeybindings } from '@/composables/useEditorKeybindings'
import { useEditorMedia } from '@/composables/useEditorMedia'
import { useResizableSplit } from '@/composables/useResizableSplit'
import { STORAGE_KEYS } from '@/utils/storage-keys'
import { resolveAutosaveInterval } from '@/utils/autosave-interval'
import { applyChromeToggle } from '@/utils/editor-chrome-toggle'
import { countWords } from '@/utils/word-count'
import { localTimeValue } from '@/utils/publication-date'
import { parseMediaCall, replaceMediaOnLine, type MediaParams } from '@/editor/mediaParams'
import EditorTab from '@/components/editor/EditorTab.vue'
import { useEditorTabs } from '@/composables/useEditorTabs'
import { useEditorKind } from '@/composables/useEditorKind'
import { useNotesEditor } from '@/composables/useNotesEditor'
import { useWikiHierarchy } from '@/composables/useWikiHierarchy'
import { useContributors } from '@/composables/useContributors'
import { useAuth as _useAuthForBack } from '@/composables/useAuth'
import { useEditorCommands } from './useEditorCommands'
import { isModalDialogOpen } from '@/utils/modal-dialog'
import { reportUnsavedWork } from '@/utils/unsaved-work'
import { useOtherUser } from '@/composables/useOtherUser'

/** Owns the post editor's document state and lifecycle. `onMissing` gets the message when the post of the route is not found. */
export function usePostEditor(onMissing: (message: string) => void) {
  const { t } = useI18n()
  const { setSiteConfig } = useLocale()
  const { relative } = useUiDates()

  // --- Editor state (shared with blocks) ---
  const es = useEditorState()
  const {
    postId,
    title, summary, byline, tags, selectedSpace, selectedCategory,
    customSlug, slugManuallyEdited, slugEditing, slug, date,
    draft, body, versionNote, publishAt, blockedTime, stored, unconfirmed, limitedEditing, visibility, sticky, parentCategory, parentSlug, license, cover,
    allSpaces, categories, allTags,
    isNew, isEditing, effectiveSlug, postStatus, scheduleBlocked, publishTime, init: initState, loadPost, reset: resetState, savesItself,
  } = es

  // --- Dirty tracking (snapshot-based) ---
  const compared = (form: EditorForm) => [...Object.values(storedForm(form, isEditing.value)), selectedSpace.value, selectedCategory.value]
  const { isDirty: formChanged, takeSnapshot, editSnapshot } = useFormSnapshot(() => compared(readEditorForm(es)))
  const formLoaded = ref(false)
  let active = true
  onBeforeUnmount(() => { active = false })

  const createsMissing = createsMissingNote()
  const route = useRoute()
  const router = useRouter()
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

  const { activeTab, setTab } = useEditorTabs(route, router)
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
    if (e.key === 'Escape' && !isModalDialogOpen()) showRightRail.value = false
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
  const loading = ref(true)
  const error = ref('')
  // Non-reactive container so the template passes the Ref itself rather than the
  // auto-unwrapped string (VersionsTab's useDiffMode binding needs the Ref).
  const errorRef = { error } as const
  const showPreview = ref(localStorage.getItem(STORAGE_KEYS.EDITOR_PREVIEW) === '1')
  const { isCompactEditor, previewLayout, syncPreviewLayout } = useEditorPreviewLayout()
  const previewTabActive = ref<'editor' | 'preview'>('editor')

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
    _auth.user.value && paramSpace && paramCategory && paramSlug
      ? `account:${_auth.user.value.id}:${paramSpace}/${paramCategory}/${paramSlug}` : undefined,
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
    ...es,
    selectedSpace, selectedCategory, isNew,
    editorView: es.editorView,
  }, { intervalMs: autosaveIntervalMs, accountId: _auth.user.value?.id ?? null })
  const { pendingDraft, scheduleAutosave } = draftAutosave

  // --- CodeMirror ---
  const { editorRef, editorView, cursorPos, wordWrap, fontSize, lineNumbersOn, tabSize, showWhitespace, tabMovesFocus, vimMode, spellCheck, init: initCM, resetBaseline, setBody: setCmBody, destroy: destroyCM } = useCodemirror({
    body,
    onDocChanged() {
      if (!ready || !active) return
      scheduleAutosave()
      liveBackendAutosave.schedule()
      schedulePreview()
    },
    onSave() {
      if (!isEditing.value || needsSave.value) {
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

  const { handleBlockDrag, handleMediaDrag, handleImportFile, handleInsertSnippet, handleSelectionFormat } = useEditorCommands(editorView, previewBlocks, body, editorTabRef)

  // --- Media ---
  const {
    allMedia, mediaLoading,
    handleMediaInsert, handleMediaFind, handleMediaChanged, loadMediaPanel,
  } = useEditorMedia({ editorView })

  const {
    draggingFile,
    onEditorDragEnter, onEditorDragLeave, onEditorDragOver, onEditorDrop,
  } = useMediaDragDrop(editorView, selectedSpace, handleMediaChanged, handleImportFile,
    e => { error.value = toErrorMessage(e, 'Could not upload the file.') })

  // --- Save ---
  const {
    saving, isUnsure, endingBlock, saveState, postChanged, refusedByChange, autosaveError, saveStatus, lastSavedAt, canSave, missingReason, hasScheduledDate,
    saveDraft, publish, schedule, publishNow, scheduleFor, updatePublished, saveAutomatically, renameSlug, duplicate: handleDuplicate, handleDelete, prepareToLeave,
  } = useEditorSave({
    loaded: formLoaded,
    title, summary, byline, tags, body, draft, date, versionNote,
    publishAt, visibility, sticky, parentCategory, parentSlug, license, cover,
    slug, customSlug, slugEditing, slugManuallyEdited,
    selectedSpace, selectedCategory, effectiveSlug,
    isEditing, postStatus, blockedTime, stored, unconfirmed, limitedEditing, savesItself, isDirty: formChanged, error,
    takeSnapshot: saved => takeSnapshot(compared(saved)), resetBaseline,
    snapshotState(state) {
      const fields = Object.keys(readEditorForm(es))
      editSnapshot((value, index) => fields[index]! in state ? state[fields[index] as keyof typeof state] : value)
    },
    draftAutosave,
    reloadHistory() {
      loadHistory()
      // Keep notes cache fresh after any save so [[ autocomplete sees the latest titles/slugs
      if (isLiveMode.value) notesCache.refresh(true)
      // Re-pull contributors — a save may have added the current user as a
      // new row (or refreshed last_seen / edit_count).
      if (isWikiMode.value && effectiveSlug.value) refreshContributors()
    },
  })
  const errors = computed(() => [...new Set([error.value, autosaveError.value])].filter(message => message !== ''))
  function dismissError(message: string) {
    if (error.value === message) error.value = ''
    if (autosaveError.value === message) autosaveError.value = ''
  }
  // After a save without an answer it is not known whether the server has what the form shows.
  const isDirty = computed(() => formChanged.value || isUnsure.value)
  reportUnsavedWork(() => isDirty.value)
  const { blocked: otherUserSignedIn } = useOtherUser()

  const needsSave = computed(() => isDirty.value || saveState.value === 'error')

  /** What the head of an article says. A state of the form that was refused is not shown in place of an article that is published by now. */
  const head = computed(() => refusedByChange.value && es.isPublic()
    ? { status: 'published' as const, publishedAt: stored.value?.publishAt || date.value }
    : { status: postStatus.value, publishedAt: publishAt.value || date.value })

  // The page takes no input while the block ends, which also takes the focus from it.
  let typedIn: Element | null = null
  watch(endingBlock, async ending => {
    if (ending) { typedIn = document.activeElement; return }
    await nextTick()
    if (document.activeElement === document.body && typedIn instanceof HTMLElement) typedIn.focus({ preventScroll: true })
    typedIn = null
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
    paused: otherUserSignedIn,
    save: saveAutomatically,
    intervalMs: autosaveIntervalMs,
  })

  // --- Image editor ---
  function handleImageClick(line: number) {
    const view = editorView.value
    if (!view || !Number.isInteger(line) || line < 1 || line > view.state.doc.lines) return

    const docLine = view.state.doc.line(line)
    const params = parseMediaCall(docLine.text)
    if (!params) return

    editingImage.value = { line, params }
  }

  function handleImageUpdate(params: MediaParams) {
    if (!editingImage.value || !editorView.value) return

    const line = editingImage.value.line
    if (line > editorView.value.state.doc.lines) {
      closeImageEditor()
      return
    }
    const docLine = editorView.value.state.doc.line(line)
    const newText = replaceMediaOnLine(docLine.text, params)

    editorView.value.dispatch({
      changes: { from: docLine.from, to: docLine.to, insert: newText },
    })

    editingImage.value = { ...editingImage.value, params: parseMediaCall(newText) ?? params }
  }

  function closeImageEditor() {
    editingImage.value = null
  }


  // --- Derived state ---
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
    if (!lastSavedAt.value || needsSave.value) return ''
    return `saved ${relative(lastSavedAt.value / 1000)}`
  })

  const wordCount = computed(() => countWords(body.value || ''))

  const attachmentsCount = computed(() => {
    const refs = new Set<string>()
    const re = /#media\("([^"]+)"\)/g
    let m
    while ((m = re.exec(body.value || '')) !== null) refs.add(m[1]!)
    return refs.size
  })

  async function handleSlugRename(newSlug: string) {
    if (isEditing.value) {
      slugEditing.value = false
      if (newSlug) await renameSlug(newSlug)
      return
    }
    customSlug.value = newSlug
    slugManuallyEdited.value = true
    if (postStatus.value === 'draft') saveDraft()
    else updatePublished()
  }

  let renamingFromRail = false
  async function handleRenameSlugFromRail() {
    if (renamingFromRail) return
    const newSlug = window.prompt(t('pages.editorPage.renameSlugPrompt'), slug.value)
    if (!newSlug || newSlug === slug.value) return
    if (!isEditing.value) return handleSlugRename(newSlug)

    // Keep a rejected prompt answer out of the form and subsequent autosaves.
    renamingFromRail = true
    try {
      await renameSlug(newSlug)
    } finally {
      renamingFromRail = false
    }
  }

  // Load media/history when switching tabs
  watch(activeTab, (tab) => {
    if (tab === 'attachments') loadMediaPanel()
    if (tab === 'versions') loadHistory()
  })

  // --- Dialogs (from ··· menu) ---
  const openDialog = ref<'license' | 'cover' | null>(null)

  // --- Quick settings popover (left rail gear button) ---
  const quickSettingsOpen = ref(false)
  const quickSettingsAnchor = ref<{ top: number; left: number; source: HTMLElement | null }>({ top: 0, left: 0, source: null })
  function toggleQuickSettings(e: MouseEvent) {
    if (quickSettingsOpen.value) {
      quickSettingsOpen.value = false
      return
    }
    const button = e.currentTarget as HTMLElement
    const rect = button.getBoundingClientRect()
    quickSettingsAnchor.value = { top: rect.top, left: rect.right + 8, source: button }
    quickSettingsOpen.value = true
  }

  // Publish/Schedule confirmation modal — gate the deliberate action behind a
  // "review what you're committing to" step. Cancel/Escape dismisses without
  // affecting state; confirm calls the real publish() / schedule().
  const publishConfirmMode = ref<null | 'publish' | 'schedule'>(null)
  /** Whether a publish time hides the post and the user may publish it now. */
  const canRelease = computed(() => canWriteSpace.value &&
    (isLiveMode.value ? publishTime.value !== null : scheduleBlocked.value && postStatus.value !== 'draft'))
  /** The time in the schedule dialog of a note or wiki page; null while it is closed. */
  const scheduleTime = ref<string | null>(null)
  const spaceName = computed(() => allSpaces.value.find(space => space.slug === selectedSpace.value)?.name ?? selectedSpace.value)
  function requestPublish() {
    if (isLiveMode.value) publishNow()
    else publishConfirmMode.value = 'publish'
  }
  function requestSchedule() {
    if (!isLiveMode.value) { publishConfirmMode.value = 'schedule'; return }
    const time = publishTime.value?.scheduledFor ?? null
    scheduleTime.value = time !== null && new Date(time) > new Date() ? localTimeValue(time) : ''
  }
  function confirmSchedule() {
    const time = new Date(scheduleTime.value ?? '')
    scheduleTime.value = null
    if (!Number.isNaN(time.getTime())) scheduleFor(time.toISOString())
  }
  function confirmPublish() {
    const mode = publishConfirmMode.value
    publishConfirmMode.value = null
    if (mode === 'publish') { if (canRelease.value) publishNow(); else publish() }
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
    syncPreviewLayout()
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
    isEditing, isDirty: needsSave, postStatus,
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
      const result = await listCategories(space)
      if (active) categories.value = destinationCategories(result, selectedCategory.value)
    } catch {
      // Either already exists or failed — let the save surface any real error
    }
  }

  // --- Load ---
  let ready = false
  onMounted(async () => {
    listTags().then(t => { if (active) allTags.value = t }).catch((e) => { console.warn('Failed to load tags:', e) })
    const settingsPromise = getSettings().catch(() => null)

    try {
      const spaces = await listSpaces()
      if (!active) return
      allSpaces.value = spaces

      if (selectedSpace.value) {
        const loadedCategories = await listCategories(selectedSpace.value)
        if (!active) return
        categories.value = destinationCategories(loadedCategories, selectedCategory.value)
      }

      if (paramSpace && paramCategory && paramSlug) {
        try {
          const post = await getPost(paramSpace, paramCategory, paramSlug)
          if (!active) return
          if (createsMissing) forgetMissingNote()
          loadPost(post, paramSlug)
          postModified.value = post.modified ?? null
          draftAutosave.setServerHash(post.title, post.body, readEditorForm(es))
          takeSnapshot()
        } catch (fetchErr: unknown) {
          if (!active) return
          if (isNotFoundError(fetchErr)) {
            if (!createsMissing) {
              onMissing(toErrorMessage(fetchErr))
              return
            }
            // Note doesn't exist yet — enter new-post mode with the slug pre-filled.
            // For daily notes, also ensure the 'daily' category exists.
            if (paramCategory === 'daily') {
              await ensureDailyCategoryExists(paramSpace)
            }
            if (!active) return
            enterNewNoteMode(paramSpace, paramCategory, paramSlug)
          } else {
            throw fetchErr  // Re-throw non-404 errors to the outer catch
          }
        }
      }

      if (isNew.value) takeSnapshot()
      draftAutosave.loadDraft()
      formLoaded.value = true
    } catch (e: unknown) {
      if (active) error.value = toErrorMessage(e, 'Could not load this page. Reload the page to try again.')
    }
    const settings = await settingsPromise
    if (!active) return
    if (settings) setSiteConfig(settings.config)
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

    if (!active) return
    await initCM({
      // Enable the Typst LSP only when (a) the instance setting is on and
      // (b) the current user can write the post's space. Non-writers fall back
      // to local Typst autocomplete without firing a futile ticket request.
      enabled: (settings?.config.editor?.tinymist_lsp ?? false) && canWriteSpace.value,
      projectRootUri: settings?.project_root_uri ?? '',
      space: paramSpace ?? '',
      documentPath: postDocumentPath(paramSpace ?? '', paramCategory ?? '', paramSlug ?? ''),
    })
    if (!active) { destroyCM(); return }
    ready = true

    // Load cached preview from IndexedDB (instant if body matches)
    // then compile fresh if needed
    if (showPreview.value) {
      await loadPreviewCache()
      compilePreview()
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
      const loadedCategories = await listCategories(sb)
      if (!active || selectedSpace.value !== sb) return
      categories.value = destinationCategories(loadedCategories, selectedCategory.value)
      if (!categories.value.some(c => c.slug === selectedCategory.value)) {
        selectedCategory.value = ''
      }
    } catch {
      if (active && selectedSpace.value === sb) categories.value = []
    }
  })

  onBeforeUnmount(() => {
    ready = false
    liveBackendAutosave.cancel()
    draftAutosave.cleanup()
    destroyCM()
    es.editorView.value = null
    cleanupPreview()
    resetState()
  })

  function preserveDraft() {
    if (!formLoaded.value) return true
    if (!isDirty.value) { draftAutosave.dropOwnCopy(); return true }
    const persisted = draftAutosave.persistDraft()
    if (!persisted) error.value = 'Local recovery failed. Save before leaving.'
    return persisted
  }
  function beforeUnload(event: BeforeUnloadEvent) {
    const preserved = preserveDraft()
    if (saving.value || !preserved) { event.preventDefault(); event.returnValue = '' }
  }
  async function prepareLeave() {
    await prepareToLeave()
    return preserveDraft()
  }
  onBeforeRouteLeave(prepareLeave)
  onBeforeRouteUpdate(async to => {
    const sameDocument = to.params.space === route.params.space &&
      to.params.category === route.params.category && to.params.slug === route.params.slug
    return sameDocument || await prepareLeave()
  })
  window.addEventListener('beforeunload', beforeUnload)
  window.addEventListener('pagehide', preserveDraft)
  function leaveAccount() {
    preserveDraft()
    active = false
    liveBackendAutosave.cancel()
    cleanupPreview()
    destroyCM()
  }
  const removeLogoutGuard = _auth.onBeforeLogout(prepareLeave)
  window.addEventListener('sakka:logout', leaveAccount)
  onBeforeUnmount(() => {
    window.removeEventListener('beforeunload', beforeUnload)
    window.removeEventListener('pagehide', preserveDraft)
    window.removeEventListener('sakka:logout', leaveAccount)
    removeLogoutGuard()
  })

  // Autosave on frontmatter changes. Local draft (localStorage) plus the
  // live-mode backend autosave both ride the same debounce — typing a title
  // or editing tags should flush to the backend in live mode, not just the
  // body changes.
  watch([title, selectedSpace, selectedCategory, date, tags, draft, summary, byline, () => isEditing.value ? '' : customSlug.value, () => !isEditing.value && slugEditing.value, slugManuallyEdited, versionNote, publishAt, visibility, sticky, license, cover, parentCategory, parentSlug], () => {
    if (!formLoaded.value || !active) return
    scheduleAutosave()
    liveBackendAutosave.schedule()
  }, { deep: true })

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

  return {
    selectedSpace, selectedCategory, slug, formattedLastSaved,
    router, backTarget, isLiveMode, saveState, postChanged,
    showPreview, showRightRail, activeTab, userInitial,
    navigatorOpen, goBack, toggleOutlineRail,
    toggleNavigator, enterFocus, toggleQuickSettings, hasLeftNavigator,
    focusMode, effectiveSlug, navigatorSearch, isWikiMode,
    outlinePlacement, outlineSide, body, cursorLine,
    license, es, slugInfoMap, onMetaRailNavigate,
    handleRenameSlugFromRail, openDialog, handleJumpToLine,
    loading, t, isNotesMode, title,
    tags, noteUpdatedAt, onNavigateToTag, breadcrumbsForCurrent,
    wikiLastEditor, wikiContributors, onNavigateToCrumb, onNavigateToAuthor,
    postId, summary, publishAt, head,
    wordCount, postStatus, scheduleBlocked, handleDuplicate, attachmentsCount,
    historyEntries, canSave, missingReason, isDirty, saving, endingBlock, limitedEditing, blockedTime,
    hasScheduledDate, isBlogMode, setTab, saveDraft,
    updatePublished, requestPublish, requestSchedule, handleInsertSnippet,
    handleSelectionFormat, error, errors, dismissError, pendingDraft,
    draftAutosave, compilePreview, exitFocus, previewLayout, isCompactEditor,
    previewTabActive, splitRatio, onEditorDragEnter, onEditorDragLeave,
    onEditorDragOver, onEditorDrop, splitDragging, draggingFile,
    splitLocked, splitZoneRef, startSplitDrag, resetSplitRatio,
    previewVisible, previewIsFullWidth, previewStatus, previewMode,
    setPreviewMode, toggleSplitLock, previewHtml, previewBlocks,
    handleImageClick, handleMediaDrag, handleBlockDrag,
    editingImage, imageEditorIsDocked, handleImageUpdate, closeImageEditor,
    quickSettingsOpen, quickSettingsAnchor, allMedia, mediaLoading,
    handleMediaInsert, handleMediaFind, handleMediaChanged, historyLoading,
    editorView, errorRef, handleSlugRename, handleDelete,
    publishConfirmMode, visibility, cover, confirmPublish,
    cancelPublish, publishTime, canRelease, scheduleTime, confirmSchedule, spaceName, saveStatus, cursorPos, lastSavedAt,
    editorRef, editorTabRef,
  }
}
