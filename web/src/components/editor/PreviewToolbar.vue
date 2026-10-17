<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import type { PreviewMode } from './PreviewPane.vue'
import EditorToolbarButton from './EditorToolbarButton.vue'

withDefaults(defineProps<{
  mode: PreviewMode
  locked: boolean
  status: 'idle' | 'compiling' | 'ok' | 'error'
  showSplitLock?: boolean
}>(), { showSplitLock: true })
const emit = defineEmits<{
  mode: [mode: PreviewMode]
  'toggle-lock': []
  focus: []
}>()
const { t } = useI18n()
</script>

<template>
  <div class="preview-toolbar" :aria-label="t('pages.editorPage.preview')">
    <span class="preview-toolbar-status" :class="{ 'is-error': status === 'error' }" role="status">
      {{ status === 'compiling' ? t('pages.editorPage.compiling') : status === 'error' ? t('editor.toolbar.previewError') : t('pages.editorPage.preview') }}
    </span>
    <div class="preview-tool-group" role="group" :aria-label="t('editor.toolbar.groups.interaction')">
      <EditorToolbarButton
        :label="t('editor.toolbar.pan')"
        :group="t('editor.toolbar.groups.interaction')"
        icon="i-carbon-move"
        :pressed="mode === 'pan'"
        @click="emit('mode', 'pan')"
      />
      <EditorToolbarButton
        :label="t('editor.toolbar.editElements')"
        :group="t('editor.toolbar.groups.interaction')"
        icon="i-carbon-edit"
        :pressed="mode === 'block'"
        @click="emit('mode', 'block')"
      />
    </div>
    <span class="preview-tool-separator" aria-hidden="true"></span>
    <div class="preview-tool-group" role="group" :aria-label="t('editor.toolbar.groups.view')">
      <EditorToolbarButton
        v-if="showSplitLock"
        :label="locked ? t('pages.editorPage.unlockSplit') : t('pages.editorPage.lockSplit')"
        :group="t('editor.toolbar.groups.view')"
        :icon="locked ? 'i-carbon-locked' : 'i-carbon-unlocked'"
        :pressed="locked"
        @click="emit('toggle-lock')"
      />
      <EditorToolbarButton
        :label="t('pages.editorPage.focusPreview')"
        :group="t('editor.toolbar.groups.view')"
        icon="i-carbon-maximize"
        @click="emit('focus')"
      />
    </div>
  </div>
</template>

<style scoped>
.preview-toolbar {
  display: flex;
  align-items: center;
  gap: 3px;
  flex-shrink: 0;
  box-sizing: border-box;
  min-height: 37px;
  padding: 4px 10px;
  border-bottom: 1px solid var(--admin-border);
  background: var(--admin-surface);
  color: var(--admin-fg);
  font-size: 12px;
  line-height: 16px;
}
.preview-toolbar-status { margin-right: auto; min-width: 0; overflow-wrap: anywhere; }
.preview-toolbar-status.is-error { color: color-mix(in srgb, var(--admin-danger) 60%, var(--admin-fg)); }
.preview-tool-group { display: flex; gap: 3px; flex-shrink: 0; }
.preview-tool-separator { width: 1px; height: 18px; margin: 0 5px; background: var(--admin-border); flex-shrink: 0; }
@media (pointer: coarse) {
  .preview-toolbar { padding-inline: 6px; }
  .preview-tool-group { gap: 0; }
  .preview-tool-separator { margin-inline: 3px; }
}
</style>
