<script setup lang="ts">
/**
 * Accessibility tab content for the editor settings page — extracted from
 * EditorSettingsDialog.vue's `activeTab === 'accessibility'` pane. Contrast
 * and focus-ring come from useAdminTheme (shared with the admin console at
 * large), not useEditorPrefs — same split the dialog always had. Every
 * data-setting-id matches buildEditorIndex()'s 'accessibility' entries.
 */
import { inject, ref, type Ref } from 'vue'
import { useI18n } from 'vue-i18n'
import SectionCard from '@/components/ui/SectionCard.vue'
import SettingRow from '@/components/settings/SettingRow.vue'
import SegmentedControl from '@/components/ui/SegmentedControl.vue'
import { useEditorPrefs } from '@/composables/useEditorPrefs'
import { useAdminTheme } from '@/composables/useAdminTheme'
import { USER_SCOPE } from '@/settings/scope'

const { t } = useI18n()

const { tabMovesFocus, setTabMovesFocus } = useEditorPrefs()
const {
  reduceMotion, setReduceMotion,
  contrast, setContrast,
  focusRing, setFocusRing,
} = useAdminTheme()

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

const contrastOptions = [
  { value: 'normal', label: t('editor.editorSettingsDialog.contrast.normal') },
  { value: 'high', label: t('editor.editorSettingsDialog.contrast.high') },
]
const focusRingOptions = [
  { value: 'default', label: t('editor.editorSettingsDialog.focusRing.default') },
  { value: 'strong', label: t('editor.editorSettingsDialog.focusRing.strong') },
]
const reduceMotionOptions = [
  { value: 'auto', label: t('editor.editorSettingsDialog.reduceMotion.matchOs') },
  { value: 'on', label: t('editor.editorSettingsDialog.reduceMotion.alwaysOn') },
  { value: 'off', label: t('editor.editorSettingsDialog.reduceMotion.alwaysOff') },
]

</script>

<template>
  <div class="space-y-5">
    <SectionCard :title="t('editor.editorSettingsDialog.sectionVision')">
      <SettingRow v-show="isSettingVisible('admin-contrast')" key-name="admin-contrast" :scope="USER_SCOPE" :initial-value="contrast" commit-mode="atomic" :commit-fn="next => setContrast(next as 'normal' | 'high')">
        <template #default="{ value, commit, disabled, controlAttrs }">
          <SegmentedControl :model-value="String(value)" :options="contrastOptions" :disabled="disabled" v-bind="controlAttrs" @update:model-value="commit" />
        </template>
      </SettingRow>
      <SettingRow v-show="isSettingVisible('admin-focus-ring')" key-name="admin-focus-ring" :scope="USER_SCOPE" :initial-value="focusRing" commit-mode="atomic" :commit-fn="next => setFocusRing(next as 'default' | 'strong')">
        <template #default="{ value, commit, disabled, controlAttrs }">
          <SegmentedControl :model-value="String(value)" :options="focusRingOptions" :disabled="disabled" v-bind="controlAttrs" @update:model-value="commit" />
        </template>
      </SettingRow>
    </SectionCard>

    <SectionCard :title="t('editor.editorSettingsDialog.sectionMotion')" v-show="isSettingVisible('admin-reduce-motion')">
      <SettingRow key-name="admin-reduce-motion" :scope="USER_SCOPE" :initial-value="reduceMotion" commit-mode="atomic" :commit-fn="next => setReduceMotion(next as 'auto' | 'on' | 'off')">
        <template #default="{ value, commit, disabled, controlAttrs }">
          <SegmentedControl :model-value="String(value)" :options="reduceMotionOptions" :disabled="disabled" v-bind="controlAttrs" @update:model-value="commit" />
        </template>
      </SettingRow>
    </SectionCard>

    <SectionCard :title="t('editor.editorSettingsDialog.sectionKeyboard')">
      <SettingRow v-show="isSettingVisible('tab-moves-focus')" key-name="tab-moves-focus" :scope="USER_SCOPE" :initial-value="tabMovesFocus" :commit-fn="next => setTabMovesFocus(Boolean(next))" />
    </SectionCard>
  </div>
</template>
