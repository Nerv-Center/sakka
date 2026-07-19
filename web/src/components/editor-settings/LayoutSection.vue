<script setup lang="ts">
/**
 * Layout tab content for the editor settings page — extracted from
 * EditorSettingsDialog.vue's `activeTab === 'layout'` pane (outline rail
 * position/placement, live preview, preview layout, editor/preview split).
 * Every data-setting-id matches buildEditorIndex()'s 'layout' entries
 * (web/src/settings/search-index.ts) so search jump-to + editor-section-anchors.test.ts
 * resolve against this component.
 */
import { inject, ref, computed, type Ref } from 'vue'
import { useI18n } from 'vue-i18n'
import SectionCard from '@/components/ui/SectionCard.vue'
import SegmentedControl from '@/components/ui/SegmentedControl.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import RangeSlider from '@/components/ui/RangeSlider.vue'
import { useEditorPrefs, type OutlineSide, type OutlinePlacement, type PreviewLayoutMode } from '@/composables/useEditorPrefs'

const { t } = useI18n()

const {
  outlineSide, outlinePlacement, splitLocked, splitRatio, previewLayout, wordWrap,
  setOutlineSide, setOutlinePlacement, setSplitLocked, setSplitRatio, setPreviewLayout,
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
        <div class="flex items-center justify-between" data-setting-id="outline-position" v-show="isSettingVisible('outline-position')">
          <div>
            <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.outlinePosition') }}</div>
            <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.si.outlinePosition.desc') }}</div>
          </div>
          <SegmentedControl
            :model-value="outlineSide"
            :options="outlineSideOptions"
            :aria-label="t('editor.editorSettingsDialog.outlinePosition')"
            @update:model-value="setOutlineSide($event as OutlineSide)"
          />
        </div>

        <div class="flex items-center justify-between gap-3" data-setting-id="outline-placement" v-show="isSettingVisible('outline-placement')">
          <div>
            <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.outlinePlacement') }}</div>
            <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.outlinePlacementDesc') }}</div>
          </div>
          <SegmentedControl
            :model-value="outlinePlacement"
            :options="outlinePlacementOptions"
            :aria-label="t('editor.editorSettingsDialog.outlinePlacement')"
            @update:model-value="setOutlinePlacement($event as OutlinePlacement)"
          />
        </div>
      </div>
    </SectionCard>

    <SectionCard :title="t('editor.editorSettingsDialog.sectionPreview')">
      <div class="flex items-center justify-between" data-setting-id="preview-layout" v-show="isSettingVisible('preview-layout')">
        <div>
          <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.previewLayoutLabel') }}</div>
          <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.previewLayoutDesc') }}</div>
        </div>
        <SegmentedControl
          :model-value="previewLayout"
          :options="previewLayoutOptions"
          :aria-label="t('editor.editorSettingsDialog.previewLayoutLabel')"
          @update:model-value="setPreviewLayout($event as PreviewLayoutMode)"
        />
      </div>
    </SectionCard>

    <SectionCard :title="t('editor.editorSettingsDialog.sectionSplit')">
      <div class="space-y-4">
        <div class="flex items-center justify-between" data-setting-id="split-lock" v-show="isSettingVisible('split-lock')">
          <div>
            <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.lockRatio') }}</div>
            <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.si.splitLock.desc') }}</div>
          </div>
          <ToggleSwitch :model-value="splitLocked" :aria-label="t('editor.editorSettingsDialog.lockRatio')" @update:model-value="setSplitLocked" />
        </div>
        <div data-setting-id="split-ratio" v-show="isSettingVisible('split-ratio')">
          <RangeSlider
            :model-value="splitRatio"
            :min="15" :max="85" :step="1"
            :label="t('editor.editorSettingsDialog.ratio')" unit="%"
            :default-value="50"
            :snaps="[25, 50, 75]"
            @update:model-value="setSplitRatio($event)"
          />
        </div>
      </div>
    </SectionCard>
  </div>
</template>
