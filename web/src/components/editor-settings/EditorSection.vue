<script setup lang="ts">
/**
 * Editor tab content for the editor settings page: the Writing card (what
 * Ctrl+V pastes in the writing view), then the code editor behavior and the
 * preview cache clear action extracted from EditorSettingsDialog.vue's
 * `activeTab === 'editor'` pane. Every data-setting-id matches
 * buildEditorIndex()'s 'editor' entries (web/src/settings/search-index.ts).
 */
import { inject, ref, computed, watch, type Ref } from 'vue'
import { useI18n } from 'vue-i18n'
import SectionCard from '@/components/ui/SectionCard.vue'
import SegmentedControl from '@/components/ui/SegmentedControl.vue'
import RangeSlider from '@/components/ui/RangeSlider.vue'
import SettingRow from '@/components/settings/SettingRow.vue'
import { USER_SCOPE } from '@/settings/scope'
import { useEditorPrefs } from '@/composables/useEditorPrefs'
import { clearAllPreviewCaches } from '@/composables/useEditorPreview'

const { t } = useI18n()

const {
  wordWrap, lineNumbersOn, tabSize, showWhitespace, vimModeOn, spellCheckOn,
  autosaveInterval, fontSize, pasteMode,
  setWordWrap, setLineNumbersOn, setTabSize, setShowWhitespace, setVimMode,
  setSpellCheck, setAutosaveInterval, previewFontSize: previewFontSizePreference, setFontSize,
  setPasteMode,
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

const pasteModeOptions = computed(() => [
  { value: 'formatted', label: t('settings.fields.paste-mode.options.formatted') },
  { value: 'plain', label: t('settings.fields.paste-mode.options.plain') },
])
const tabSizeOptions = [2, 4, 8].map(n => ({ value: String(n), label: String(n) }))
const autosaveOptions = computed(() => [
  { value: '500', label: t('editor.editorSettingsDialog.autosaveFast') },
  { value: '2000', label: t('editor.editorSettingsDialog.autosaveNormal') },
  { value: '5000', label: t('editor.editorSettingsDialog.autosaveRelaxed') },
])

const fontCommitted = ref(fontSize.value)
const fontPreview = ref(fontSize.value)
const fontEditing = ref(false)
watch(fontSize, (value) => {
  if (!fontEditing.value) {
    fontCommitted.value = value
    fontPreview.value = value
  }
})

async function commitFontSize(next: unknown) {
  const value = Number(next)
  fontSize.value = fontCommitted.value
  try {
    await setFontSize(value)
    fontCommitted.value = value
  } finally {
    fontEditing.value = false
    fontPreview.value = fontSize.value
  }
}

function previewFontSize(value: number) {
  fontEditing.value = true
  fontPreview.value = value
  previewFontSizePreference(value)
}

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
    <SectionCard :title="t('editor.editorSettingsDialog.writingTitle')">
      <SettingRow v-show="isSettingVisible('paste-mode')" key-name="paste-mode" :scope="USER_SCOPE" :initial-value="pasteMode" commit-mode="atomic" :commit-fn="next => setPasteMode(next === 'plain' ? 'plain' : 'formatted')">
        <template #default="{ value, commit, disabled, controlAttrs }">
          <SegmentedControl :model-value="String(value)" :options="pasteModeOptions" :disabled="disabled" v-bind="controlAttrs" @update:model-value="commit" />
        </template>
      </SettingRow>
    </SectionCard>

    <SectionCard :title="t('editor.editorSettingsDialog.sectionCodeEditor')">
      <div class="space-y-4">
        <SettingRow v-show="isSettingVisible('word-wrap')" key-name="word-wrap" :scope="USER_SCOPE" :initial-value="wordWrap" :commit-fn="next => setWordWrap(Boolean(next))" />

        <SettingRow v-show="isSettingVisible('line-numbers')" key-name="line-numbers" :scope="USER_SCOPE" :initial-value="lineNumbersOn" :commit-fn="next => setLineNumbersOn(Boolean(next))" />

        <SettingRow v-show="isSettingVisible('tab-size')" key-name="tab-size" :scope="USER_SCOPE" :initial-value="tabSize" commit-mode="atomic" :commit-fn="next => setTabSize(Number(next))">
          <template #default="{ value, commit, disabled, controlAttrs }">
            <SegmentedControl :model-value="String(value)" :options="tabSizeOptions" :disabled="disabled" v-bind="controlAttrs" @update:model-value="value => commit(Number(value))" />
          </template>
        </SettingRow>

        <SettingRow v-show="isSettingVisible('show-whitespace')" key-name="show-whitespace" :scope="USER_SCOPE" :initial-value="showWhitespace" :commit-fn="next => setShowWhitespace(Boolean(next))" />

        <SettingRow v-show="isSettingVisible('vim-mode')" key-name="vim-mode" :scope="USER_SCOPE" :initial-value="vimModeOn" :commit-fn="next => setVimMode(Boolean(next))" />

        <SettingRow v-show="isSettingVisible('spell-check')" key-name="spell-check" :scope="USER_SCOPE" :initial-value="spellCheckOn" :commit-fn="next => setSpellCheck(Boolean(next))" />

        <SettingRow v-show="isSettingVisible('autosave-interval')" key-name="autosave-interval" :scope="USER_SCOPE" :initial-value="autosaveInterval" commit-mode="atomic" :commit-fn="next => setAutosaveInterval(Number(next))">
          <template #default="{ value, commit, disabled, controlAttrs }">
            <SegmentedControl :model-value="String(value)" :options="autosaveOptions" :disabled="disabled" v-bind="controlAttrs" @update:model-value="value => commit(Number(value))" />
          </template>
        </SettingRow>

        <SettingRow v-show="isSettingVisible('font-size')" key-name="font-size" :scope="USER_SCOPE" :initial-value="fontCommitted" commit-mode="atomic" :commit-fn="commitFontSize">
          <template #default="{ commit, disabled, controlAttrs }">
            <RangeSlider
              :model-value="fontPreview"
              :min="10" :max="24" :step="1" unit="px"
              :default-value="13"
              :snaps="[10, 13, 16, 20, 24]"
              :disabled="disabled"
              v-bind="controlAttrs"
              @update:model-value="previewFontSize"
              @change="commit"
            />
          </template>
        </SettingRow>
      </div>
    </SectionCard>

    <SectionCard :title="t('editor.editorSettingsDialog.sectionCache')">
      <div class="flex items-center justify-between">
        <div>
          <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.previewCache') }}</div>
          <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.previewCacheDesc') }}</div>
        </div>
        <div class="flex items-center gap-2.5">
          <span v-if="cleared" class="text-xs text-admin-success-text">{{ t('editor.editorSettingsDialog.cacheCleared') }}</span>
          <button
            type="button"
            class="px-3 py-1.5 text-xs rounded-md border border-admin-border text-admin-muted bg-admin-surface hover:bg-admin-danger-soft hover:border-admin-danger-border hover:text-admin-danger-text cursor-pointer transition-colors"
            @click="handleClearAll"
          >{{ t('editor.editorSettingsDialog.clearAll') }}</button>
        </div>
      </div>
    </SectionCard>
  </div>
</template>
