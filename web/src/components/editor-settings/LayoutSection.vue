<script setup lang="ts">
/**
 * Layout tab content for the editor settings page — extracted from
 * EditorSettingsDialog.vue's `activeTab === 'layout'` pane (outline rail
 * position/placement, live preview, preview layout, editor/preview split).
 * Every data-setting-id matches buildEditorIndex()'s 'layout' entries
 * (web/src/settings/search-index.ts) so search jump-to + editor-section-anchors.test.ts
 * resolve against this component.
 */
import { inject, ref, computed, watch, type Ref } from 'vue'
import { useI18n } from 'vue-i18n'
import SectionCard from '@/components/ui/SectionCard.vue'
import SegmentedControl from '@/components/ui/SegmentedControl.vue'
import RangeSlider from '@/components/ui/RangeSlider.vue'
import SettingRow from '@/components/settings/SettingRow.vue'
import { USER_SCOPE } from '@/settings/scope'
import { useEditorPrefs, type OutlineSide, type OutlinePlacement, type PreviewLayoutMode } from '@/composables/useEditorPrefs'

const { t } = useI18n()

const {
  outlineSide, outlinePlacement, splitLocked, splitRatio, previewLayout, wordWrap,
  setOutlineSide, setOutlinePlacement, setSplitLocked, previewSplitRatio: previewSplitRatioPreference, setSplitRatio, setPreviewLayout,
} = useEditorPrefs()

// Search context provided by EditorSettingsPage (same shape/key
// EditorSettingsDialog.vue provides and AppearanceSettings.vue injects) so
// this section's rows filter as-you-type too, not just Appearance's.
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

const outlineSideOptions = computed(() => [
  { value: 'left', label: t('editor.editorSettingsDialog.left') },
  { value: 'right', label: t('editor.editorSettingsDialog.right') },
])
const outlinePlacementOptions = computed(() => [
  { value: 'inline', label: t('editor.editorSettingsDialog.inline') },
  { value: 'floating', label: t('editor.editorSettingsDialog.floating') },
  { value: 'pinned', label: t('editor.editorSettingsDialog.pinned') },
])
const previewLayoutOptions = computed(() => [
  { value: 'split', label: t('editor.editorSettingsDialog.split') },
  { value: 'tab', label: t('editor.editorSettingsDialog.tab') },
])

const splitCommitted = ref(splitRatio.value)
const splitPreview = ref(splitRatio.value)
const splitEditing = ref(false)
watch(splitRatio, (value) => {
  if (!splitEditing.value) {
    splitCommitted.value = value
    splitPreview.value = value
  }
})

async function commitSplitRatio(next: unknown) {
  const value = Number(next)
  // Restore the persisted baseline just long enough for the preference
  // adapter to capture it for rollback; the setter reapplies the draft
  // synchronously before awaiting the backend.
  splitRatio.value = splitCommitted.value
  try {
    await setSplitRatio(value)
    splitCommitted.value = value
  } finally {
    splitEditing.value = false
    splitPreview.value = splitRatio.value
  }
}

function previewSplitRatio(value: number) {
  splitEditing.value = true
  splitPreview.value = value
  previewSplitRatioPreference(value)
}
</script>

<template>
  <div class="space-y-5">
    <!-- Live layout preview — illustrates the current outline/split choices. -->
    <div class="rounded-lg border border-admin-border bg-admin-bg p-3">
      <div class="flex gap-1" style="height: 110px">
        <div v-if="outlinePlacement === 'pinned' && outlineSide === 'left'" class="w-7 shrink-0 rounded-md bg-admin-accent-soft ring-1 ring-admin-accent flex flex-col items-stretch pt-1 gap-0.5 px-1">
          <div class="h-1 rounded bg-admin-accent" style="width: 70%"></div>
          <div class="h-1 rounded bg-admin-accent" style="width: 90%; margin-left: 3px"></div>
          <div class="h-1 rounded bg-admin-accent" style="width: 60%; margin-left: 3px"></div>
        </div>
        <div class="flex-1 flex flex-col rounded-md border border-admin-border bg-admin-surface overflow-hidden shadow-sm relative">
          <div class="h-3.5 bg-admin-bg border-b border-admin-border flex items-center px-1.5 gap-1 shrink-0">
            <div class="w-1.5 h-1.5 rounded-full bg-admin-border"></div>
            <div class="w-8 h-1 rounded bg-admin-border"></div>
            <div class="flex-1"></div>
            <div class="w-1.5 h-1.5 rounded bg-admin-border"></div>
            <div class="w-1.5 h-1.5 rounded bg-admin-border"></div>
            <div class="w-6 h-1.5 rounded bg-admin-accent"></div>
          </div>
          <div class="h-4 border-b border-admin-border flex items-center px-1.5 shrink-0">
            <div class="w-16 h-1.5 rounded bg-admin-border"></div>
          </div>
          <div class="h-3 border-b border-admin-border flex items-center px-1.5 gap-1 shrink-0">
            <div class="w-2 h-1 rounded bg-admin-border"></div>
            <div class="w-2 h-1 rounded bg-admin-border"></div>
            <div class="w-2 h-1 rounded bg-admin-border"></div>
          </div>
          <div v-if="previewLayout === 'tab'" class="h-3.5 border-b border-admin-border flex items-center px-1.5 gap-2 shrink-0">
            <div class="px-1 border-b border-admin-accent"><div class="w-4 h-1 rounded bg-admin-accent"></div></div>
            <div class="w-4 h-1 rounded bg-admin-border"></div>
          </div>
          <div class="flex-1 flex overflow-hidden relative">
            <div v-if="outlinePlacement === 'inline' && outlineSide === 'left'" class="w-7 shrink-0 border-r border-admin-border bg-admin-accent-soft flex flex-col items-stretch pt-1 gap-0.5 px-1">
              <div class="h-1 rounded bg-admin-accent" style="width: 70%"></div>
              <div class="h-1 rounded bg-admin-accent" style="width: 90%; margin-left: 3px"></div>
              <div class="h-1 rounded bg-admin-accent" style="width: 60%; margin-left: 3px"></div>
            </div>
            <div
              class="bg-[#1e1e2e] flex flex-col p-1 gap-0.5"
              :style="previewLayout === 'split' ? { flex: splitRatio + ' 1 0%' } : { flex: 1 }"
            >
              <div class="h-0.5 rounded bg-[#585b70]" :style="{ width: wordWrap ? '100%' : '70%' }"></div>
              <div class="h-0.5 rounded bg-[#6c7086]" :style="{ width: wordWrap ? '90%' : '110%' }"></div>
              <div class="h-0.5 rounded bg-[#585b70]" :style="{ width: '50%' }"></div>
              <div class="h-0.5 rounded bg-[#6c7086]" :style="{ width: wordWrap ? '80%' : '95%' }"></div>
            </div>
            <template v-if="previewLayout === 'split'">
              <div class="w-0.5 bg-admin-accent shrink-0"></div>
              <div class="bg-admin-surface flex flex-col p-1 gap-0.5" :style="{ flex: (100 - splitRatio) + ' 1 0%' }">
                <div class="w-8 h-1 rounded bg-admin-fg"></div>
                <div class="w-10 h-0.5 rounded bg-admin-border"></div>
                <div class="w-6 h-3 rounded bg-admin-bg"></div>
              </div>
            </template>
            <div v-if="outlinePlacement === 'inline' && outlineSide === 'right'" class="w-7 shrink-0 border-l border-admin-border bg-admin-accent-soft flex flex-col items-stretch pt-1 gap-0.5 px-1">
              <div class="h-1 rounded bg-admin-accent" style="width: 70%"></div>
              <div class="h-1 rounded bg-admin-accent" style="width: 90%; margin-left: 3px"></div>
              <div class="h-1 rounded bg-admin-accent" style="width: 60%; margin-left: 3px"></div>
            </div>
            <div
              v-if="outlinePlacement === 'floating'"
              class="absolute top-0 bottom-0 w-7 bg-admin-accent-soft flex flex-col items-stretch pt-1 gap-0.5 px-1 shadow-md ring-1 ring-admin-accent"
              :class="outlineSide === 'left' ? 'left-0' : 'right-0'"
            >
              <div class="h-1 rounded bg-admin-accent" style="width: 70%"></div>
              <div class="h-1 rounded bg-admin-accent" style="width: 90%; margin-left: 3px"></div>
              <div class="h-1 rounded bg-admin-accent" style="width: 60%; margin-left: 3px"></div>
            </div>
          </div>
          <div class="h-2.5 bg-[#1e1e2e] border-t border-[#313244] flex items-center px-1.5 shrink-0">
            <div class="w-1 h-1 rounded-full bg-emerald-400"></div>
          </div>
        </div>
        <div v-if="outlinePlacement === 'pinned' && outlineSide === 'right'" class="w-7 shrink-0 rounded-md bg-admin-accent-soft ring-1 ring-admin-accent flex flex-col items-stretch pt-1 gap-0.5 px-1">
          <div class="h-1 rounded bg-admin-accent" style="width: 70%"></div>
          <div class="h-1 rounded bg-admin-accent" style="width: 90%; margin-left: 3px"></div>
          <div class="h-1 rounded bg-admin-accent" style="width: 60%; margin-left: 3px"></div>
        </div>
      </div>
    </div>

    <SectionCard :title="t('editor.editorSettingsDialog.sectionOutlineRail')">
      <div class="space-y-4">
        <SettingRow v-show="isSettingVisible('sidebar-side')" key-name="sidebar-side" :scope="USER_SCOPE" :initial-value="outlineSide" commit-mode="atomic" :commit-fn="next => setOutlineSide(next as OutlineSide)">
          <template #default="{ value, commit, disabled, controlAttrs }">
            <SegmentedControl :model-value="String(value)" :options="outlineSideOptions" :disabled="disabled" v-bind="controlAttrs" @update:model-value="commit" />
          </template>
        </SettingRow>

        <SettingRow v-show="isSettingVisible('sidebar-mode')" key-name="sidebar-mode" :scope="USER_SCOPE" :initial-value="outlinePlacement" commit-mode="atomic" :commit-fn="next => setOutlinePlacement(next as OutlinePlacement)">
          <template #default="{ value, commit, disabled, controlAttrs }">
            <SegmentedControl :model-value="String(value)" :options="outlinePlacementOptions" :disabled="disabled" v-bind="controlAttrs" @update:model-value="commit" />
          </template>
        </SettingRow>
      </div>
    </SectionCard>

    <SectionCard :title="t('editor.editorSettingsDialog.sectionPreview')">
      <SettingRow v-show="isSettingVisible('preview-layout')" key-name="preview-layout" :scope="USER_SCOPE" :initial-value="previewLayout" commit-mode="atomic" :commit-fn="next => setPreviewLayout(next as PreviewLayoutMode)">
        <template #default="{ value, commit, disabled, controlAttrs }">
          <SegmentedControl :model-value="String(value)" :options="previewLayoutOptions" :disabled="disabled" v-bind="controlAttrs" @update:model-value="commit" />
        </template>
      </SettingRow>
    </SectionCard>

    <SectionCard :title="t('editor.editorSettingsDialog.sectionSplit')">
      <div class="space-y-4">
        <SettingRow v-show="isSettingVisible('split-locked')" key-name="split-locked" :scope="USER_SCOPE" :initial-value="splitLocked" :commit-fn="next => setSplitLocked(Boolean(next))" />
        <SettingRow v-show="isSettingVisible('split-ratio')" key-name="split-ratio" :scope="USER_SCOPE" :initial-value="splitCommitted" commit-mode="atomic" :commit-fn="commitSplitRatio">
          <template #default="{ commit, disabled, controlAttrs }">
            <RangeSlider
              :model-value="splitPreview"
              :min="15" :max="85" :step="1" unit="%"
              :default-value="50"
              :snaps="[25, 50, 75]"
              :disabled="disabled"
              v-bind="controlAttrs"
              @update:model-value="previewSplitRatio"
              @change="commit"
            />
          </template>
        </SettingRow>
      </div>
    </SectionCard>
  </div>
</template>
