<script setup lang="ts">
/**
 * Editor tab content for the editor settings page — extracted from
 * EditorSettingsDialog.vue's `activeTab === 'editor'` pane (code editor
 * behavior + the preview cache clear action). Every data-setting-id matches
 * buildEditorIndex()'s 'editor' entries (web/src/settings/search-index.ts).
 */
import { inject, ref, computed, type Ref } from 'vue'
import { useI18n } from 'vue-i18n'
import SectionCard from '@/components/ui/SectionCard.vue'
import SegmentedControl from '@/components/ui/SegmentedControl.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import RangeSlider from '@/components/ui/RangeSlider.vue'
import { useEditorPrefs } from '@/composables/useEditorPrefs'
import { clearAllPreviewCaches } from '@/composables/useEditorPreview'

const { t } = useI18n()

const {
  wordWrap, lineNumbersOn, tabSize, showWhitespace, vimModeOn, spellCheckOn,
  autosaveInterval, fontSize,
  setWordWrap, setLineNumbersOn, setTabSize, setShowWhitespace, setVimMode,
  setSpellCheck, setAutosaveInterval, setFontSize,
} = useEditorPrefs()

interface SettingsSearchContext {
  isFiltering: Readonly<Ref<boolean>>
  matchingIds: Readonly<Ref<Set<string>>>
  isSettingVisible: (id: string) => boolean
}
const searchCtx = inject<SettingsSearchContext>('settingsSearchContext', {
  isFiltering: ref(false) as Readonly<Ref<boolean>>,
  matchingIds: ref(new Set<string>()) as Readonly<Ref<Set<string>>>,
  isSettingVisible: () => true,
})
const isSettingVisible = searchCtx.isSettingVisible

const tabSizeOptions = [2, 4, 8].map(n => ({ value: String(n), label: String(n) }))
const autosaveOptions = computed(() => [
  { value: '500', label: t('editor.editorSettingsDialog.autosaveFast') },
  { value: '2000', label: t('editor.editorSettingsDialog.autosaveNormal') },
  { value: '5000', label: t('editor.editorSettingsDialog.autosaveRelaxed') },
])

// No live editor/compiler is mounted here (this is a standalone settings
// page, not the editor itself), so unlike EditorSettingsDialog's
// @clear-cache -> clearAllPreviewCaches(); compilePreview() there is
// nothing to visibly recompile — a transient confirmation is the only
// feedback the user gets that the click did something.
const cleared = ref(false)
let clearedTimer: ReturnType<typeof setTimeout> | null = null
function handleClearAll() {
  clearAllPreviewCaches()
  cleared.value = true
  if (clearedTimer) clearTimeout(clearedTimer)
  clearedTimer = setTimeout(() => { cleared.value = false }, 2000)
}
</script>

<template>
  <div class="space-y-5">
    <SectionCard :title="t('editor.editorSettingsDialog.sectionCodeEditor')">
      <div class="space-y-4">
        <div class="flex items-center justify-between" data-setting-id="word-wrap" v-show="isSettingVisible('word-wrap')">
          <div>
            <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.si.wordWrap.label') }}</div>
            <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.si.wordWrap.desc') }}</div>
          </div>
          <ToggleSwitch :model-value="wordWrap" :aria-label="t('editor.editorSettingsDialog.si.wordWrap.label')" @update:model-value="setWordWrap" />
        </div>

        <div class="flex items-center justify-between" data-setting-id="line-numbers" v-show="isSettingVisible('line-numbers')">
          <div>
            <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.si.lineNumbers.label') }}</div>
            <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.si.lineNumbers.desc') }}</div>
          </div>
          <ToggleSwitch :model-value="lineNumbersOn" :aria-label="t('editor.editorSettingsDialog.si.lineNumbers.label')" @update:model-value="setLineNumbersOn" />
        </div>

        <div class="flex items-center justify-between gap-3" data-setting-id="tab-size" v-show="isSettingVisible('tab-size')">
          <div>
            <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.si.tabSize.label') }}</div>
            <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.si.tabSize.desc') }}</div>
          </div>
          <SegmentedControl
            :model-value="String(tabSize)"
            :options="tabSizeOptions"
            :aria-label="t('editor.editorSettingsDialog.si.tabSize.label')"
            @update:model-value="setTabSize(Number($event))"
          />
        </div>

        <div class="flex items-center justify-between" data-setting-id="show-whitespace" v-show="isSettingVisible('show-whitespace')">
          <div>
            <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.si.showWhitespace.label') }}</div>
            <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.si.showWhitespace.desc') }}</div>
          </div>
          <ToggleSwitch :model-value="showWhitespace" :aria-label="t('editor.editorSettingsDialog.si.showWhitespace.label')" @update:model-value="setShowWhitespace" />
        </div>

        <div class="flex items-center justify-between" data-setting-id="vim-mode" v-show="isSettingVisible('vim-mode')">
          <div>
            <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.si.vimMode.label') }}</div>
            <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.vimModeDesc') }}</div>
          </div>
          <ToggleSwitch :model-value="vimModeOn" :aria-label="t('editor.editorSettingsDialog.si.vimMode.label')" @update:model-value="setVimMode" />
        </div>

        <div class="flex items-center justify-between" data-setting-id="spell-check" v-show="isSettingVisible('spell-check')">
          <div>
            <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.si.spellCheck.label') }}</div>
            <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.spellCheckDesc') }}</div>
          </div>
          <ToggleSwitch :model-value="spellCheckOn" :aria-label="t('editor.editorSettingsDialog.si.spellCheck.label')" @update:model-value="setSpellCheck" />
        </div>

        <div class="flex items-center justify-between gap-3" data-setting-id="autosave-interval" v-show="isSettingVisible('autosave-interval')">
          <div>
            <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.si.autosaveInterval.label') }}</div>
            <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.autosaveDesc') }}</div>
          </div>
          <SegmentedControl
            :model-value="String(autosaveInterval)"
            :options="autosaveOptions"
            :aria-label="t('editor.editorSettingsDialog.si.autosaveInterval.label')"
            @update:model-value="setAutosaveInterval(Number($event))"
          />
        </div>

        <div data-setting-id="font-size" v-show="isSettingVisible('font-size')">
          <RangeSlider
            :model-value="fontSize"
            :min="10" :max="24" :step="1"
            :label="t('editor.editorSettingsDialog.si.fontSize.label')" unit="px"
            :default-value="13"
            :snaps="[10, 13, 16, 20, 24]"
            @update:model-value="setFontSize($event)"
          />
        </div>
      </div>
    </SectionCard>

    <SectionCard :title="t('editor.editorSettingsDialog.sectionCache')">
      <div class="flex items-center justify-between">
        <div>
          <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.previewCache') }}</div>
          <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.previewCacheDesc') }}</div>
        </div>
        <div class="flex items-center gap-2.5">
          <span v-if="cleared" class="text-xs text-admin-success">{{ t('editor.editorSettingsDialog.cacheCleared') }}</span>
          <button
            type="button"
            class="px-3 py-1.5 text-xs rounded-md border border-admin-border text-admin-muted bg-admin-surface hover:bg-admin-accent-soft hover:border-red-200 hover:text-red-500 cursor-pointer transition-colors"
            @click="handleClearAll"
          >{{ t('editor.editorSettingsDialog.clearAll') }}</button>
        </div>
      </div>
    </SectionCard>
  </div>
</template>
