<script setup lang="ts">
/**
 * Accessibility tab content for the editor settings page — extracted from
 * EditorSettingsDialog.vue's `activeTab === 'accessibility'` pane. Contrast
 * and focus-ring come from useAdminTheme (shared with the admin console at
 * large), not useEditorPrefs — same split the dialog always had. Every
 * data-setting-id matches buildEditorIndex()'s 'accessibility' entries.
 */
import { inject, ref, computed, type Ref } from 'vue'
import { useI18n } from 'vue-i18n'
import SectionCard from '@/components/ui/SectionCard.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import { useEditorPrefs } from '@/composables/useEditorPrefs'
import { useAdminTheme } from '@/composables/useAdminTheme'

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

const reduceMotionOptions = computed(() => [
  { value: 'auto' as const, label: t('editor.editorSettingsDialog.reduceMotion.matchOs'),   desc: t('editor.editorSettingsDialog.reduceMotion.matchOsDesc') },
  { value: 'on'   as const, label: t('editor.editorSettingsDialog.reduceMotion.alwaysOn'),  desc: t('editor.editorSettingsDialog.reduceMotion.alwaysOnDesc') },
  { value: 'off'  as const, label: t('editor.editorSettingsDialog.reduceMotion.alwaysOff'), desc: t('editor.editorSettingsDialog.reduceMotion.alwaysOffDesc') },
])
const contrastOptions = computed(() => [
  { value: 'normal' as const, label: t('editor.editorSettingsDialog.contrast.normal'), desc: t('editor.editorSettingsDialog.contrast.normalDesc') },
  { value: 'high'   as const, label: t('editor.editorSettingsDialog.contrast.high'),   desc: t('editor.editorSettingsDialog.contrast.highDesc') },
])
const focusRingOptions = computed(() => [
  { value: 'default' as const, label: t('editor.editorSettingsDialog.focusRing.default'), desc: t('editor.editorSettingsDialog.focusRing.defaultDesc') },
  { value: 'strong'  as const, label: t('editor.editorSettingsDialog.focusRing.strong'),  desc: t('editor.editorSettingsDialog.focusRing.strongDesc') },
])
</script>

<template>
  <div class="space-y-5">
    <SectionCard :title="t('editor.editorSettingsDialog.sectionVision')">
      <div class="space-y-3" data-setting-id="contrast" v-show="isSettingVisible('contrast') || isSettingVisible('focus-ring')">
        <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.si.contrast.label') }}</div>
        <div class="space-y-2" role="radiogroup" :aria-label="t('editor.editorSettingsDialog.si.contrast.label')">
          <label
            v-for="opt in contrastOptions"
            :key="opt.value"
            class="flex items-start gap-2.5 px-3 py-2 rounded-md border border-admin-border cursor-pointer transition-colors hover:border-admin-accent hover:bg-admin-accent-soft"
            :class="{ 'border-admin-accent bg-admin-accent-soft': contrast === opt.value }"
          >
            <input
              type="radio"
              class="mt-0.5"
              :checked="contrast === opt.value"
              :value="opt.value"
              name="editor-page-admin-contrast"
              @change="setContrast(opt.value)"
            />
            <div>
              <div class="text-sm text-admin-fg" :class="{ 'text-admin-accent font-medium': contrast === opt.value }">{{ opt.label }}</div>
              <div class="text-xs text-admin-muted mt-0.5">{{ opt.desc }}</div>
            </div>
          </label>
        </div>

        <div class="text-sm text-admin-fg pt-2" data-setting-id="focus-ring">{{ t('editor.editorSettingsDialog.si.focusRing.label') }}</div>
        <div class="space-y-2" role="radiogroup" :aria-label="t('editor.editorSettingsDialog.si.focusRing.label')">
          <label
            v-for="opt in focusRingOptions"
            :key="opt.value"
            class="flex items-start gap-2.5 px-3 py-2 rounded-md border border-admin-border cursor-pointer transition-colors hover:border-admin-accent hover:bg-admin-accent-soft"
            :class="{ 'border-admin-accent bg-admin-accent-soft': focusRing === opt.value }"
          >
            <input
              type="radio"
              class="mt-0.5"
              :checked="focusRing === opt.value"
              :value="opt.value"
              name="editor-page-admin-focus-ring"
              @change="setFocusRing(opt.value)"
            />
            <div>
              <div class="text-sm text-admin-fg" :class="{ 'text-admin-accent font-medium': focusRing === opt.value }">{{ opt.label }}</div>
              <div class="text-xs text-admin-muted mt-0.5">{{ opt.desc }}</div>
            </div>
          </label>
        </div>
      </div>
    </SectionCard>

    <SectionCard :title="t('editor.editorSettingsDialog.sectionMotion')" data-setting-id="reduce-motion" v-show="isSettingVisible('reduce-motion')">
      <div class="space-y-3">
        <div class="text-xs text-admin-muted">
          {{ t('editor.editorSettingsDialog.motionHint') }}
        </div>
        <div class="space-y-2" role="radiogroup" :aria-label="t('editor.editorSettingsDialog.si.reduceMotion.label')">
          <label
            v-for="opt in reduceMotionOptions"
            :key="opt.value"
            class="flex items-start gap-2.5 px-3 py-2 rounded-md border border-admin-border cursor-pointer transition-colors hover:border-admin-accent hover:bg-admin-accent-soft"
            :class="{ 'border-admin-accent bg-admin-accent-soft': reduceMotion === opt.value }"
          >
            <input
              type="radio"
              class="mt-0.5"
              :checked="reduceMotion === opt.value"
              :value="opt.value"
              name="editor-page-admin-reduce-motion"
              @change="setReduceMotion(opt.value)"
            />
            <div>
              <div class="text-sm text-admin-fg" :class="{ 'text-admin-accent font-medium': reduceMotion === opt.value }">{{ opt.label }}</div>
              <div class="text-xs text-admin-muted mt-0.5">{{ opt.desc }}</div>
            </div>
          </label>
        </div>
      </div>
    </SectionCard>

    <SectionCard :title="t('editor.editorSettingsDialog.sectionKeyboard')">
      <div class="flex items-center justify-between gap-3" data-setting-id="tab-moves-focus" v-show="isSettingVisible('tab-moves-focus')">
        <div>
          <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.si.tabMovesFocus.label') }}</div>
          <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.tabMovesFocusDesc') }}</div>
        </div>
        <ToggleSwitch :model-value="tabMovesFocus" :aria-label="t('editor.editorSettingsDialog.si.tabMovesFocus.label')" @update:model-value="setTabMovesFocus" />
      </div>
    </SectionCard>
  </div>
</template>
