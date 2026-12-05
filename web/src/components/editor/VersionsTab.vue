<script setup lang="ts">
import { ref, shallowRef, watch } from 'vue'
import type { EditorView } from '@codemirror/view'
import { useI18n } from 'vue-i18n'
import HistoryPanel from './HistoryPanel.vue'
import DiffBanner from './DiffBanner.vue'
import { useDiffMode } from '@/composables/useDiffMode'
import { useEditorState } from '@/composables/useEditorState'
import { useUiDates } from '@/composables/useUiDates'
import type { VersionEntry } from '@/api/types'

const props = defineProps<{
  entries: VersionEntry[]
  loading: boolean
  editorView: EditorView | null
  error: import('vue').Ref<string>
}>()

const { t } = useI18n()
const { body, slug, selectedSpace, selectedCategory, title } = useEditorState()
const { relative: formatRelative } = useUiDates()

// Wrap entries prop as a reactive ref for useDiffMode
const historyEntriesRef = ref<VersionEntry[]>(props.entries)
watch(() => props.entries, (v) => { historyEntriesRef.value = v })

// Wrap editorView prop as a reactive ref so useDiffMode can dispatch to it
const editorViewRef = shallowRef<EditorView | null>(props.editorView)
watch(() => props.editorView, (v: EditorView | null) => { editorViewRef.value = v })

const {
  diffMode, diffVersionId, diffVersionLabel, diffLoading,
  restoringVersion, diffOldLeft,
  diffCanGoNewer, diffCanGoOlder,
  mergeRef,
  enterDiffMode, exitDiffMode, toggleDiffSide, navigateDiffVersion, handleRestore,
} = useDiffMode({
  body,
  slug,
  selectedSpace,
  selectedCategory,
  error: props.error,
  title,
  editorView: editorViewRef,
  historyEntries: historyEntriesRef,
  formatTimestamp: formatRelative,
})
</script>

<template>
  <div class="versions-tab">
    <!-- Left pane: version list -->
    <div class="left-pane">
      <HistoryPanel
        :entries="entries"
        :loading="loading"
        :active-version-id="diffVersionId"
        :diff-loading="diffLoading"
        @enter-diff="enterDiffMode"
      />
    </div>

    <!-- Right pane: diff view or empty state -->
    <div class="right-pane">
      <template v-if="diffMode && diffVersionId">
        <DiffBanner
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
          <div ref="mergeRef" class="merge-mount"></div>
        </DiffBanner>
      </template>
      <div v-else class="empty-state">
        {{ entries.length === 0
          ? t('editor.versionsTab.emptyNew')
          : t('editor.versionsTab.emptySelect') }}
      </div>
    </div>
  </div>
</template>

<style scoped>
.versions-tab {
  flex: 1;
  display: flex;
  min-height: 0;
  overflow: hidden;
}

.left-pane {
  width: 280px;
  flex-shrink: 0;
  border-right: 1px solid var(--admin-border);
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.right-pane {
  flex: 1;
  display: flex;
  flex-direction: column;
  min-width: 0;
  overflow: hidden;
}

.merge-mount {
  flex: 1;
  overflow: hidden;
}

.empty-state {
  flex: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--admin-muted);
  font-size: 13px;
  padding: 32px;
  text-align: center;
  line-height: 1.5;
}
</style>
