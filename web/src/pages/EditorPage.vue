<script setup lang="ts">
import { ref, watch, type Component } from 'vue'
import { useRoute, useRouter } from 'vue-router'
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
import '@/editor/codemirror-tooltip.css'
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
import { useEditorViewMode } from '@/composables/useEditorViewMode'
import { useBlockDrag } from '@/composables/useBlockDrag'
import { useEditorPanels } from '@/composables/useEditorPanels'
import { useEditorLifecycle } from '@/composables/useEditorLifecycle'
import { EDITOR_BLOCKS } from '@/editor/blocks'
import ImageEditPanel from '@/components/editor/ImageEditPanel.vue'
import ImageEditPopover from '@/components/editor/ImageEditPopover.vue'
import PreviewPane from '@/components/editor/PreviewPane.vue'

const { formatRelative } = useLocale()

// --- Editor state (shared with blocks) ---
const es = useEditorState()
const {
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
  headerBlocks, layoutEditMode,
  handleHeaderDragStart, handleHeaderDragOver, handleHeaderDrop, handleHeaderDragEnd,
} = useEditorLayout()

function getBlockComponent(key: string): Component | undefined {
  return EDITOR_BLOCKS.find(b => b.key === key)?.component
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
const error = ref('')
const showPreview = ref(localStorage.getItem('sakka-editor-preview') === '1')
// Legacy compat: activePanel still used by keybindings/layout — will be removed in top bar refactor
const activePanel = ref<string | null>(null)

// --- Toolbar ref (for floating sidebar CSS var) ---
const toolbarRef = ref<HTMLElement | null>(null)

// --- Theme CSS for preview ---
const previewThemeCss = ref('')

const {
  previewHtml, previewBlocks, previewStatus,
  schedulePreview, compilePreview,
  clearAllCaches: clearAllPreviewCaches,
  loadPersistentCache: loadPreviewCache,
  cleanup: cleanupPreview,
} = useEditorPreview(
  body, showPreview,
  paramSpace && paramCategory && paramSlug ? `${paramSpace}/${paramCategory}/${paramSlug}` : undefined,
)

// --- History entries (shared between diff mode and panels) ---
const historyEntries = ref<import('@/api/types').VersionEntry[]>([])

// --- Diff mode (must come before useEditorViewMode which reads diffMode) ---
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

// --- View mode: preview layout, focus mode, image editor ---
const {
  previewLayout, previewTabActive,
  focusMode, enterFocus, exitFocus,
  previewMode, setPreviewMode,
  previewVisible, previewIsFullWidth,
  editingImage, imageEditorIsDocked,
  handleImageClick, handleImageUpdate, closeImageEditor,
} = useEditorViewMode({ showPreview, diffMode, editorView: es.editorView })

// --- Panels: sidebar, metadata, history, multi-media picker ---
const {
  showSidebar, sidebarModeRef, sidebarIsFloating,
  showMetadata, toggleMetadata,
  historyLoading, loadHistory,
  mediaPickerMode, openMediaPicker: doOpenMediaPicker, handleMultiMediaSelect: doMultiMediaSelect,
  handleImportFile,
} = useEditorPanels({
  editorView: es.editorView,
  focusMode,
  selectedSpace, selectedCategory, slug, body,
  historyEntries,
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
})

// Sync editorView into shared state
watch(editorView, (v) => { es.editorView.value = v })

// --- Media ---
const {
  showMediaPicker, allMedia, mediaLoading,
  handleMediaSelect, handleMediaInsert, handleMediaFind, handleMediaChanged, loadMediaPanel,
} = useEditorMedia({ editorView })

function openMediaPicker(mode: 'single' | 'carousel' | 'compare' = 'single') {
  doOpenMediaPicker(mode, showMediaPicker, loadMediaPanel)
}

function handleMultiMediaSelect(urls: string[], options?: { fit?: string }) {
  showMediaPicker.value = false
  doMultiMediaSelect(urls, options)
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

// --- Block/media drag-to-reorder ---
const { handleBlockDrag, handleMediaDrag } = useBlockDrag(
  editorView,
  () => previewBlocks.value,
)

// --- Dialogs (from ··· menu) ---
const openDialog = ref<'publish' | 'license' | 'cover' | 'editor-settings' | null>(null)

const splitZoneRef = ref<HTMLElement | null>(null)
const { ratio: splitRatio, locked: splitLocked, dragging: splitDragging, startDrag: startSplitDrag, resetRatio: resetSplitRatio, toggleLock: toggleSplitLock } = useResizableSplit(editorView)

// --- Panel / UI ---
function toggleLayoutMode() {
  layoutEditMode.value = !layoutEditMode.value
}

/** Re-read settings from localStorage after the settings dialog closes */
function syncSettings() {
  previewLayout.value = (localStorage.getItem('sakka-editor-preview-layout') as 'split' | 'tab') || 'split'
  splitLocked.value = localStorage.getItem('sakka-editor-split-locked') === '1'
  splitRatio.value = parseFloat(localStorage.getItem('sakka-editor-split') ?? '50')
  sidebarModeRef.value = (localStorage.getItem('sakka-sidebar-mode') as 'inline' | 'floating') || 'inline'
  wordWrap.value = localStorage.getItem('sakka-editor-wordwrap') === '1'
  fontSize.value = parseInt(localStorage.getItem('sakka-editor-fontsize') ?? '13', 10)
}

// --- Keyboard shortcuts ---
useEditorKeybindings({
  isEditing, isDirty, postStatus,
  showPreview, showSidebar, activePanel, layoutEditMode, showMediaPicker, diffMode, focusMode,
  saveDraft, updatePublished, toggleLayoutMode, exitDiffMode,
})

// --- Lifecycle: load, watchers, cleanup ---
useEditorLifecycle({
  paramSpace, paramCategory, paramSlug,
  title, selectedSpace, selectedCategory, date, tags, draft, summary,
  customSlug, slugEditing, publishAt, visibility, sticky, license, cover,
  allSpaces, categories, allTags, isNew, body,
  loading, error, showPreview, previewThemeCss, toolbarRef,
  focusMode, previewTabActive, layoutEditMode,
  editorView: es.editorView,
  loadPost, takeSnapshot,
  scheduleAutosave, compilePreview, loadPreviewCache, cleanupPreview, resetState,
  initCM, destroyCM, destroyMergeView,
  draftAutosave: {
    setServerHash: draftAutosave.setServerHash,
    loadDraft: draftAutosave.loadDraft,
    cleanup: draftAutosave.cleanup,
  },
})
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
      @go-back="router.push('/posts')"
      @navigate="q => router.push({ path: '/posts', query: q })"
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

    <!-- Insert toolbar (hidden in focus mode) -->
    <InsertToolbar v-if="!focusMode" :editor-view="editorView" @open-media-picker="openMediaPicker($event || 'single')" @import-file="handleImportFile" />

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

      <!-- Inline sidebar (inside the split zone for proper flex layout) -->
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

  </div>
</template>

