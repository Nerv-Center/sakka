<script setup lang="ts">
import { ref, shallowRef, computed, watch, onMounted, onBeforeUnmount, nextTick, type Component } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { EditorState } from '@codemirror/state'
import { EditorView, keymap, lineNumbers } from '@codemirror/view'
import { defaultKeymap, history, historyKeymap } from '@codemirror/commands'
import { closeBrackets, closeBracketsKeymap } from '@codemirror/autocomplete'
import { bracketMatching } from '@codemirror/language'
import { oneDark } from '@codemirror/theme-one-dark'
import { gutterDiffExtension, setBaseline } from '@/editor/gutterDiff'
import { ensureSakkaImport as ensureSakkaImportUtil } from '@/editor/ensureImport'
import { mediaFilename } from '@/utils/mediaPath'
import { startHoverHighlighter, stopHoverHighlighter } from '@/editor/hoverHighlight'
import { typstLanguage } from '@/editor/typstHighlight'
import { typstAutocomplete, setLibCompletions } from '@/editor/typstAutocomplete'
import { lintGutter } from '@codemirror/lint'
import { typstLspExtension } from '@/editor/lspClient'
import {
  getPost, createPost, updatePost, deletePost,
  listSpaces, listCategories, listTags, listLibModules,
  getPostHistory, listMedia, getSettings,
} from '@/api/client'
import type { VersionEntry, MediaEntry } from '@/api/types'
import { toErrorMessage } from '@/utils/error'
import MediaPickerModal from '@/components/MediaPickerModal.vue'
import EditorToolbar from '@/components/editor/EditorToolbar.vue'
import InsertToolbar from '@/components/editor/InsertToolbar.vue'
import HistoryPanel from '@/components/editor/HistoryPanel.vue'
import DiffBanner from '@/components/editor/DiffBanner.vue'
import PostMediaPanel from '@/components/editor/PostMediaPanel.vue'
import LayoutPanel from '@/components/editor/LayoutPanel.vue'
import { useLocale } from '@/composables/useLocale'
import { useEditorState } from '@/composables/useEditorState'
import { useEditorLayout } from '@/composables/useEditorLayout'
import { useFormSnapshot } from '@/composables/useFormSnapshot'
import { useEditorPreview } from '@/composables/useEditorPreview'
import { useDraftAutosave } from '@/composables/useDraftAutosave'
import { useDiffMode } from '@/composables/useDiffMode'
import { useMediaDragDrop } from '@/composables/useMediaDragDrop'
import { EDITOR_BLOCKS } from '@/editor/blocks'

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
const PANEL_STORAGE_KEY = 'sakka-editor-panel'
const activePanel = ref<string | null>(localStorage.getItem(PANEL_STORAGE_KEY))

// --- Composables ---
const showPreview = computed(() => activePanel.value === 'preview')
const showHistory = computed(() => activePanel.value === 'history')
const showPostMedia = computed(() => activePanel.value === 'media')

const {
  previewSrcdoc, previewStatus,
  schedulePreview, compilePreview,
  cleanup: cleanupPreview,
} = useEditorPreview(body, showPreview)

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

const showMediaPicker = ref(false)
const allMedia = ref<MediaEntry[]>([])
const mediaLoading = ref(false)

function handleMediaChanged() {
  listMedia().then(m => { allMedia.value = m }).catch(() => {})
}

const {
  draggingFile,
  onEditorDragEnter, onEditorDragLeave, onEditorDragOver, onEditorDrop,
} = useMediaDragDrop(es.editorView, selectedSpace, handleMediaChanged)

// --- Panel / UI ---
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
let ready = false
let lspEnabled = false
let projectRootUri = ''

const canSave = computed(() =>
  title.value.trim() !== '' &&
  selectedSpace.value !== '' &&
  selectedCategory.value !== '' &&
  effectiveSlug.value !== '' &&
  !saving.value
)

// --- Load ---
onMounted(async () => {
  startHoverHighlighter()
  // Non-blocking: fetch tags and lib modules for autocomplete
  listTags().then(t => { allTags.value = t }).catch(() => {})
  listLibModules().then(mods => { setLibCompletions(mods) }).catch(() => {})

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
  stopHoverHighlighter()
  layoutEditMode.value = false
  editorView.value?.destroy()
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
watch(activePanel, (id, oldId) => {
  if (id) localStorage.setItem(PANEL_STORAGE_KEY, id)
  else localStorage.removeItem(PANEL_STORAGE_KEY)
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

function ensureSakkaImport(symbol: string) {
  if (!editorView.value) return
  ensureSakkaImportUtil(editorView.value, symbol)
}

function handleMediaSelect(url: string) {
  ensureSakkaImport('media')
  insertSnippet(`#media("${mediaFilename(url)}")`)
  showMediaPicker.value = false
}

function handleMediaInsert(url: string) {
  ensureSakkaImport('media')
  insertSnippet(`#media("${mediaFilename(url)}")`)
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

// --- Save ---
const hasScheduledDate = computed(() => {
  if (!publishAt.value) return false
  const dt = new Date(publishAt.value)
  return !isNaN(dt.getTime()) && dt > new Date()
})

async function doSave() {
  if (!canSave.value) return
  draftAutosave.cancelPending()

  saving.value = true
  error.value = ''

  try {
    if (isEditing.value) {
      const slugPayload = slugEditing.value && customSlug.value !== slug.value
        ? customSlug.value : undefined
      const oldDraftKey = draftAutosave.draftKey()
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
      slug.value = result.slug
      slugManuallyEdited.value = false
      customSlug.value = ''
      router.replace(`/editor/${selectedSpace.value}/${selectedCategory.value}/${result.slug}`)
    }
    saveStatus.value = 'saved'
    versionNote.value = ''
    takeSnapshot()

    draftAutosave.setServerHash(title.value, body.value)
    draftAutosave.clearDraft()

    if (editorView.value) {
      editorView.value.dispatch({ effects: setBaseline.of(editorView.value.state.doc.toString()) })
    }

    if (showHistory.value) loadHistory()
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Save failed')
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
  doSave()
}

function updatePublished() {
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
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Delete failed')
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
