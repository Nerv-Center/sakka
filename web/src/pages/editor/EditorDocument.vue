<script setup lang="ts">
/* theme-palette-file: the post editor is a full-viewport (bareLayout) writing
   room that stays light by design — it frames a literal white blog-preview pane
   and a CodeMirror surface. Adapting it to dark mode is a separate focused pass
   (the editor surface + CodeMirror theme decided together), not part of the
   admin-chrome sweep, so this file is exempt from the gray/accent token rules. */
import EditorStatusBar from '@/components/editor/EditorStatusBar.vue'
import EditorDialog from '@/components/ui/EditorDialog.vue'
import LicenseBlock from '@/components/editor/LicenseBlock.vue'
import CoverBlock from '@/components/editor/CoverBlock.vue'
import QuickSettingsPopover from '@/components/editor/QuickSettingsPopover.vue'
import ImageEditPanel from '@/components/editor/ImageEditPanel.vue'
import ImageEditPopover from '@/components/editor/ImageEditPopover.vue'
import PreviewPane from '@/components/editor/PreviewPane.vue'
import PreviewToolbar from '@/components/editor/PreviewToolbar.vue'
import LeftAppRail from '@/components/editor/LeftAppRail.vue'
import TopBar from '@/components/editor/TopBar.vue'
import ManuscriptHead from '@/components/editor/ManuscriptHead.vue'
import NoteHead from '@/components/editor/NoteHead.vue'
import WikiPageHead from '@/components/editor/WikiPageHead.vue'
import EditorErrorBar from '@/components/editor/EditorErrorBar.vue'
import ScheduleDialog from '@/components/editor/ScheduleDialog.vue'
import EditorTabStrip from '@/components/editor/EditorTabStrip.vue'
import EditorTab from '@/components/editor/EditorTab.vue'
import OutlinePanel from '@/components/editor/OutlinePanel.vue'
import EditorMetaRail from '@/components/editor/EditorMetaRail.vue'
import EditorSidebar from '@/components/editor/EditorSidebar.vue'
import NavigatorPanel from '@/components/editor/NavigatorPanel.vue'
import AttachmentsTab from '@/components/editor/AttachmentsTab.vue'
import VersionsTab from '@/components/editor/VersionsTab.vue'
import SettingsTab from '@/components/editor/SettingsTab.vue'
import PublishConfirmModal from '@/components/editor/PublishConfirmModal.vue'
import { usePostEditor } from './usePostEditor'
import { useUiDates } from '@/composables/useUiDates'
import { useOtherUser } from '@/composables/useOtherUser'

const emit = defineEmits<{ missing: [message: string] }>()

const {
  editorRef, editorTabRef,
  selectedSpace,
  selectedCategory,
  slug,
  formattedLastSaved,
  router,
  backTarget,
  isLiveMode,
  saveState,
  postChanged,
  endingBlock,
  limitedEditing,
  blockedTime,
  showPreview,
  showRightRail,
  activeTab,
  userInitial,
  navigatorOpen,
  goBack,
  toggleOutlineRail,
  toggleNavigator,
  enterFocus,
  toggleQuickSettings,
  hasLeftNavigator,
  focusMode,
  effectiveSlug,
  navigatorSearch,
  isWikiMode,
  outlinePlacement,
  outlineSide,
  body,
  cursorLine,
  license,
  es,
  slugInfoMap,
  onMetaRailNavigate,
  handleRenameSlugFromRail,
  openDialog,
  handleJumpToLine,
  loading,
  t,
  isNotesMode,
  title,
  tags,
  noteUpdatedAt,
  onNavigateToTag,
  breadcrumbsForCurrent,
  wikiLastEditor,
  wikiContributors,
  onNavigateToCrumb,
  onNavigateToAuthor,
  postId,
  summary,
  publishAt,
  head,
  wordCount,
  postStatus,
  scheduleBlocked,
  handleDuplicate,
  attachmentsCount,
  historyEntries,
  canSave,
  missingReason,
  isDirty,
  hasScheduledDate,
  isBlogMode,
  setTab,
  saveDraft,
  updatePublished,
  requestPublish,
  requestSchedule,
  handleInsertSnippet,
  handleSelectionFormat,
  errors,
  dismissError,
  pendingDraft,
  draftAutosave,
  compilePreview,
  exitFocus,
  previewLayout,
  isCompactEditor,
  previewTabActive,
  splitRatio,
  onEditorDragEnter,
  onEditorDragLeave,
  onEditorDragOver,
  onEditorDrop,
  splitDragging,
  draggingFile,
  splitLocked,
  splitZoneRef,
  startSplitDrag,
  resetSplitRatio,
  previewVisible,
  previewIsFullWidth,
  previewStatus,
  previewMode,
  setPreviewMode,
  toggleSplitLock,
  previewHtml,
  previewBlocks,
  handleImageClick,
  handleMediaDrag,
  handleBlockDrag,
  editingImage,
  imageEditorIsDocked,
  handleImageUpdate,
  closeImageEditor,
  quickSettingsOpen,
  quickSettingsAnchor,
  allMedia,
  mediaLoading,
  handleMediaInsert,
  handleMediaFind,
  handleMediaChanged,
  historyLoading,
  editorView,
  errorRef,
  handleSlugRename,
  handleDelete,
  publishConfirmMode,
  visibility,
  cover,
  confirmPublish,
  cancelPublish,
  publishTime,
  canRelease,
  scheduleTime,
  confirmSchedule,
  spaceName,
  saveStatus,
  cursorPos,
  lastSavedAt
} = usePostEditor(message => { emit('missing', message) })
const { relative } = useUiDates()
const { blocked: otherUserSignedIn } = useOtherUser()
</script>


<template>
  <!-- Full-viewport wrapper — the Typst editor owns its own chrome (no bundle sidebar).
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
    <div class="flex-1 flex overflow-hidden min-h-0" :inert="endingBlock || undefined">

    <!-- Left app rail -->
    <LeftAppRail
      :show-preview="showPreview"
      :show-rail="showRightRail"
      :focus-mode-available="activeTab === 'editor'"
      :user-initial="userInitial"
      :show-navigator="isLiveMode"
      :navigator-open="navigatorOpen"
      @go-back="goBack"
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
        @delete="handleDelete"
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
      :limited="limitedEditing"
      :publish-time="publishTime"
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
      :limited="limitedEditing"
      :publish-time="publishTime"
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
      :published-at="head.publishedAt"
      :word-count="wordCount"
      :status="head.status"
      :blocked-time="scheduleBlocked ? blockedTime : null"
      :limited="limitedEditing"
      @update:title="title = $event"
      @update:summary="summary = $event"
      @update:tags="tags = $event"
      @duplicate="handleDuplicate"
      @delete="handleDelete"
    />

    <!-- Tab strip — Save/Publish actions hidden in live mode (notes + wiki are
         always-live; autosave handles persistence). Blog keeps the explicit
         Save draft / Publish controls. -->
    <EditorTabStrip
      :active-tab="activeTab"
      :attachments-count="attachmentsCount"
      :versions-count="historyEntries.length"
      :can-save="canSave && !otherUserSignedIn"
      :missing-reason="missingReason"
      :is-dirty="isDirty"
      :save-state="saveState"
      :post-changed="postChanged"
      :post-status="postStatus"
      :has-scheduled-date="hasScheduledDate"
      :show-save-actions="isBlogMode"
      :can-release="canRelease"
      @change-tab="setTab"
      @save-draft="saveDraft"
      @update="updatePublished"
      @publish="requestPublish"
      @schedule="requestSchedule"
    >
      <template v-if="isCompactEditor && activeTab === 'editor'" #view-switch>
        <div class="compact-view-switch" role="group" :aria-label="t('pages.editorPage.preview')">
          <button type="button" :aria-pressed="!showPreview || previewTabActive === 'editor'"
            @click="previewTabActive = 'editor'">{{ t('pages.editorPage.tabEditor') }}</button>
          <button type="button" :aria-pressed="showPreview && previewTabActive === 'preview'"
            @click="showPreview = true; previewTabActive = 'preview'; compilePreview()">{{ t('pages.editorPage.tabPreview') }}</button>
        </div>
      </template>
    </EditorTabStrip>

    <template v-if="activeTab !== 'editor'">
      <EditorErrorBar v-for="message in errors" :key="message" :message="message" @dismiss="dismissError(message)" />
    </template>

    <!-- Editor tab content — v-show (not v-if) keeps CodeMirror's DOM mounted
         across tab switches; otherwise the EditorView loses its parent node and
         the editor area renders empty when you come back. -->
    <div v-show="activeTab === 'editor'" class="flex-1 flex flex-col overflow-hidden min-h-0">

    <!-- EditorTab: TypstToolbar + floating SelectionFormatBar + SlashCommandPopover -->
    <EditorTab
      v-show="!isCompactEditor || !previewVisible || !!focusMode"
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
    <EditorErrorBar v-for="message in errors" :key="message" :message="message" @dismiss="dismissError(message)" />

    <!-- Draft recovery banner -->
    <div v-if="pendingDraft" class="px-4 py-2 bg-amber-50 border-b border-amber-200 flex items-center gap-2 shrink-0">
      <div class="i-carbon-warning-alt text-amber-500 text-base shrink-0"></div>
      <span class="text-xs text-amber-800">
        {{ t('pages.editorPage.draftRecoveryMsg', { time: relative(pendingDraft.timestamp / 1000) }) }}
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
    <div v-if="showPreview && previewLayout === 'tab' && !focusMode && !isCompactEditor" class="flex items-center bg-white border-b border-gray-200 shrink-0 px-3">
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
          :license="license"
          :default-license="es.siteConfig.value?.default_license ?? null"
          :slug-map="slugInfoMap"
          @navigate="onMetaRailNavigate"
          @rename-slug="handleRenameSlugFromRail"
          @change-license="openDialog = 'license'"
          @delete="handleDelete"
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
          <PreviewToolbar
            v-if="(previewLayout === 'split' || isCompactEditor) && !focusMode"
            :show-split-lock="previewLayout === 'split'"
            :mode="previewMode"
            :locked="splitLocked"
            :status="previewStatus"
            @mode="setPreviewMode"
            @toggle-lock="toggleSplitLock"
            @focus="enterFocus('preview')"
          />
          <PreviewPane
            :html="previewHtml"
            :mode="previewMode"
            :blocks="previewBlocks"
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
            :inert="endingBlock"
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
          :license="license"
          :default-license="es.siteConfig.value?.default_license ?? null"
          :slug-map="slugInfoMap"
          @navigate="onMetaRailNavigate"
          @rename-slug="handleRenameSlugFromRail"
          @change-license="openDialog = 'license'"
          @delete="handleDelete"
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
    <EditorDialog v-if="openDialog === 'license'" :title="t('pages.editorPage.licenseTitle')" @close="openDialog = null">
      <div :inert="endingBlock || undefined"><LicenseBlock zone="panel" /></div>
    </EditorDialog>

    <EditorDialog v-if="openDialog === 'cover'" :title="t('pages.editorPage.coverImageTitle')" @close="openDialog = null">
      <div :inert="endingBlock || undefined"><CoverBlock zone="panel" /></div>
    </EditorDialog>

    <QuickSettingsPopover
      v-if="quickSettingsOpen"
      :top="quickSettingsAnchor.top"
      :left="quickSettingsAnchor.left"
      :source="quickSettingsAnchor.source"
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

    <ScheduleDialog
      v-if="scheduleTime !== null"
      v-model="scheduleTime"
      :kind="isWikiMode ? 'page' : 'note'"
      :post-title="title"
      :space="spaceName"
      :visibility="visibility"
      :busy="!canSave"
      @schedule="confirmSchedule"
      @close="scheduleTime = null"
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
        @delete="handleDelete"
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
        :inert="endingBlock || undefined"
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
        @delete="handleDelete"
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
.compact-view-switch { display: flex; gap: 8px; }
.compact-view-switch button {
  min-height: 44px; padding: 0 4px; border: 0; border-bottom: 2px solid transparent;
  background: transparent; color: var(--admin-muted); font-size: 13px; cursor: pointer;
}
.compact-view-switch button[aria-pressed="true"] { color: var(--admin-accent); border-bottom-color: var(--admin-accent); }
.compact-view-switch button:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: -2px; }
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
