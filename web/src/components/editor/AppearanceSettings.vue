<script setup lang="ts">
import { inject, ref, watch, type Ref } from 'vue'
import { useI18n } from 'vue-i18n'
import SettingRow from '@/components/settings/SettingRow.vue'
import SegmentedControl from '@/components/ui/SegmentedControl.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import ColorSeedInput from '@/components/ui/ColorSeedInput.vue'
import { useAdminTheme } from '@/composables/useAdminTheme'
import { useEditorTheme, type EditorThemeOverride } from '@/composables/useEditorTheme'
import { USER_SCOPE } from '@/settings/scope'
import { toErrorMessage } from '@/utils/error'
import {
  DEFAULT_SEED,
  type AdminThemeMode,
  type AdminRailStyle,
  type AdminFontDisplay,
  type AdminBgPreset,
} from '@/utils/admin-tokens'

const { t } = useI18n()
const {
  seed, mode, railStyle, fontDisplay, bgPreset,
  previewSeed, setSeed, setMode, setRailStyle, setFontDisplay, setBgPreset, resetToDefaults,
} = useAdminTheme()
const { override: editorThemeOverride, setOverride: setEditorThemeOverride } = useEditorTheme()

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

// Kept for callers that still invoke this while navigating old search data.
defineExpose({ expandAdvanced: () => {} })

const modeOptions = [
  { value: 'auto', label: t('admin.theme.modeAuto') },
  { value: 'light', label: t('admin.theme.modeLight') },
  { value: 'dark', label: t('admin.theme.modeDark') },
]
const backgroundOptions = ['auto', 'paper', 'slate', 'white', 'sepia'].map(value => ({
  slug: value,
  name: t(`admin.theme.bg${value.charAt(0).toUpperCase()}${value.slice(1)}`),
}))
const fontOptions = [
  { value: 'serif', label: t('admin.theme.fontSerif') },
  { value: 'sans', label: t('admin.theme.fontSans') },
]
const railOptions = [
  { value: 'dark', label: t('admin.theme.railDark') },
  { value: 'follow', label: t('admin.theme.railFollow') },
]
const editorThemeOptions = [
  { value: 'auto', label: t('admin.theme.editorAuto') },
  { value: 'light', label: t('admin.theme.editorLight') },
  { value: 'dark', label: t('admin.theme.editorDark') },
]

const seedCommitted = ref(seed.value)
const seedPreview = ref(seed.value)
const seedEditing = ref(false)
const resetError = ref('')
watch(seed, (value) => {
  if (!seedEditing.value) {
    seedCommitted.value = value
    seedPreview.value = value
  }
})
function previewThemeSeed(value: string) {
  seedEditing.value = true
  seedPreview.value = value
  previewSeed(value)
}
async function commitThemeSeed(next: unknown) {
  const value = String(next)
  seed.value = seedCommitted.value
  try {
    await setSeed(value)
    seedCommitted.value = value
  } finally {
    seedEditing.value = false
    seedPreview.value = seed.value
  }
}
function resetAppearance() {
  seedCommitted.value = DEFAULT_SEED
  seedPreview.value = DEFAULT_SEED
  resetError.value = ''
  void resetToDefaults().catch((error: unknown) => {
    resetError.value = toErrorMessage(error, t('settings.row.couldNotSave'))
  })
}
</script>

<template>
  <div class="appearance-settings">
    <SettingRow v-show="isSettingVisible('admin-theme-mode')" key-name="admin-theme-mode" :scope="USER_SCOPE" :initial-value="mode" commit-mode="atomic" :commit-fn="next => setMode(next as AdminThemeMode)">
      <template #default="{ value, commit, disabled, controlAttrs }">
        <SegmentedControl :model-value="String(value)" :options="modeOptions" :disabled="disabled" v-bind="controlAttrs" @update:model-value="commit" />
      </template>
    </SettingRow>
    <SettingRow v-show="isSettingVisible('admin-theme-seed')" key-name="admin-theme-seed" :scope="USER_SCOPE" :initial-value="seedCommitted" commit-mode="atomic" :commit-fn="commitThemeSeed">
      <template #default="{ commit, disabled, controlAttrs }">
        <ColorSeedInput
          :model-value="seedPreview"
          :disabled="disabled"
          :aria-describedby="controlAttrs['aria-describedby']"
          :aria-busy="controlAttrs['aria-busy']"
          :aria-invalid="controlAttrs['aria-invalid']"
          @update:model-value="previewThemeSeed"
          @change="commit"
        />
      </template>
    </SettingRow>
    <SettingRow v-show="isSettingVisible('admin-bg-preset')" key-name="admin-bg-preset" :scope="USER_SCOPE" :initial-value="bgPreset" commit-mode="atomic" :commit-fn="next => setBgPreset(next as AdminBgPreset)">
      <template #default="{ value, commit, disabled, controlAttrs }">
        <SearchSelect :model-value="String(value)" :options="backgroundOptions" :disabled="disabled" :searchable="false" :clearable="false" size="sm" v-bind="controlAttrs" @update:model-value="commit" />
      </template>
    </SettingRow>
    <SettingRow v-show="isSettingVisible('admin-font-display')" key-name="admin-font-display" :scope="USER_SCOPE" :initial-value="fontDisplay" commit-mode="atomic" :commit-fn="next => setFontDisplay(next as AdminFontDisplay)">
      <template #default="{ value, commit, disabled, controlAttrs }">
        <SegmentedControl :model-value="String(value)" :options="fontOptions" :disabled="disabled" v-bind="controlAttrs" @update:model-value="commit" />
      </template>
    </SettingRow>
    <SettingRow v-show="isSettingVisible('admin-rail-style')" key-name="admin-rail-style" :scope="USER_SCOPE" :initial-value="railStyle" commit-mode="atomic" :commit-fn="next => setRailStyle(next as AdminRailStyle)">
      <template #default="{ value, commit, disabled, controlAttrs }">
        <SegmentedControl :model-value="String(value)" :options="railOptions" :disabled="disabled" v-bind="controlAttrs" @update:model-value="commit" />
      </template>
    </SettingRow>
    <SettingRow v-show="isSettingVisible('editor-theme-override')" key-name="editor-theme-override" :scope="USER_SCOPE" :initial-value="editorThemeOverride" commit-mode="atomic" :commit-fn="next => setEditorThemeOverride(next as EditorThemeOverride)">
      <template #default="{ value, commit, disabled, controlAttrs }">
        <SegmentedControl :model-value="String(value)" :options="editorThemeOptions" :disabled="disabled" v-bind="controlAttrs" @update:model-value="commit" />
      </template>
    </SettingRow>

    <p v-if="resetError" class="text-xs text-admin-danger-text mt-3" role="alert">{{ resetError }}</p>
    <button type="button" class="reset-btn" @click="resetAppearance">
      {{ t('admin.theme.reset') }}
    </button>
  </div>
</template>

<style scoped>
.appearance-settings { display: flex; flex-direction: column; }
.reset-btn {
  align-self: flex-start;
  margin-top: 14px;
  background: var(--admin-surface);
  border: 1px solid var(--admin-border);
  color: var(--admin-muted);
  padding: 6px 14px;
  border-radius: 3px;
  font-size: 11px;
  cursor: pointer;
  font-family: ui-sans-serif, system-ui, sans-serif;
}
.reset-btn:hover { background: var(--admin-accent-soft); color: var(--admin-accent-text); }
</style>
