<script setup lang="ts">
/**
 * The editor's fast-path settings surface (mockups/settings-shell-ia.html
 * state 3) — the left rail's gear button opens this instead of the old
 * 762-line EditorSettingsDialog. Six most-touched controls, all bound
 * directly to useEditorPrefs()'s reactive singleton (same state the full
 * /settings/editor page reads/writes), plus a link out to that page for
 * everything else.
 *
 * Mounted while open; a mood-web popover placed at the `top`/`left` point,
 * rendered in place, which the browser shows in the top layer. Opened from
 * `source` (the rail's prefs button), which closes it and gets focus back.
 */
import { ref, computed, onMounted } from 'vue'
import { usePopover } from 'mood-web/vue'
import { useI18n } from 'vue-i18n'
import { RouterLink } from 'vue-router'
import SegmentedControl from '@/components/ui/SegmentedControl.vue'
import RangeSlider from '@/components/ui/RangeSlider.vue'
import NumberStepper from '@/components/ui/NumberStepper.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import { useEditorPrefs, type PreviewLayoutMode } from '@/composables/useEditorPrefs'
import { PreferenceWriteSupersededError } from '@/settings/userPreferenceWriter'
import { toErrorMessage } from '@/utils/error'

const props = defineProps<{
  /** Anchor point in viewport px — the trigger button's bounding rect
   *  (top, right + gap). The popover's top left corner goes there; it goes
   *  above the point when it does not fit below, and keeps 8 px from the
   *  viewport edges. */
  top: number
  left: number
  /** The button that opened it; a press on it closes the popover. */
  source?: HTMLElement | null
}>()
const emit = defineEmits<{ close: [] }>()
const { t } = useI18n()

const {
  previewLayout, splitRatio, fontSize, wordWrap, vimModeOn, autosaveInterval,
  setPreviewLayout, previewSplitRatio, setSplitRatio, setFontSize, setWordWrap, setVimMode, setAutosaveInterval,
  load,
} = useEditorPrefs()

const saveError = ref('')
let saveGeneration = 0
function savePreference(request: Promise<void>) {
  const generation = ++saveGeneration
  saveError.value = ''
  void request.then(
    () => { if (generation === saveGeneration) saveError.value = '' },
    (error: unknown) => {
      if (error instanceof PreferenceWriteSupersededError) return
      if (generation === saveGeneration) {
        saveError.value = toErrorMessage(error, t('settings.row.couldNotSave'))
      }
    },
  )
}

// Mount-time load: localStorage first, then API-authoritative override —
// same call every useEditorPrefs consumer makes from its own onMounted
// (see UserSettingsPage.vue) so reopening the popover re-syncs against
// the latest state instead of trusting a stale app-boot-time fetch.
onMounted(() => { load() })

const previewLayoutOptions = computed(() => [
  { value: 'split', label: t('editor.editorSettingsDialog.split') },
  { value: 'tab', label: t('editor.editorSettingsDialog.tab') },
])
const autosaveOptions = computed(() => [
  { value: '500', label: t('editor.editorSettingsDialog.autosaveFast') },
  { value: '2000', label: t('editor.editorSettingsDialog.autosaveNormal') },
  { value: '5000', label: t('editor.editorSettingsDialog.autosaveRelaxed') },
])

// --- Placement and dismissal (Escape, a press outside) are mood-web's ---
const popoverRef = ref<HTMLElement | null>(null)
const { controller } = usePopover(popoverRef, ref(null), {
  anchor: () => ({ x: props.left, y: props.top }),
  offset: 0,
  initialFocus: 'first',
})
onMounted(() => { controller.value?.open({ source: props.source ?? undefined }) })
// Reported at `beforetoggle`, in the task of the close, so the parent's open
// state is current when the next press arrives; `toggle` comes a task later.
function reportClose(event: ToggleEvent) {
  if (event.newState === 'closed') emit('close')
}
</script>

<template>
  <div
    ref="popoverRef"
    data-testid="quick-settings-popover"
    class="fixed w-[280px] bg-admin-surface border border-admin-border rounded-xl shadow-xl p-3.5"
    role="dialog"
    :aria-label="t('editor.quickSettings.heading')"
    @beforetoggle="reportClose"
  >
    <h4 class="text-[10.5px] font-semibold tracking-[0.14em] uppercase text-admin-muted mb-2.5">{{ t('editor.quickSettings.heading') }}</h4>
    <p v-if="saveError" class="text-xs text-admin-danger-text mb-2" role="alert">{{ saveError }}</p>

    <div class="flex items-center justify-between gap-2.5 py-1.5 text-[13px] text-admin-fg">
      <span>{{ t('editor.editorSettingsDialog.si.previewLayout.label') }}</span>
      <SegmentedControl
        :model-value="previewLayout"
        :options="previewLayoutOptions"
        :aria-label="t('editor.editorSettingsDialog.si.previewLayout.label')"
        @update:model-value="savePreference(setPreviewLayout($event as PreviewLayoutMode))"
      />
    </div>

    <div class="py-1.5 border-t border-admin-border">
      <RangeSlider
        :model-value="splitRatio"
        :min="15" :max="85" :step="1"
        :label="t('editor.quickSettings.splitRatio')" unit="%"
        compact
        @update:model-value="previewSplitRatio"
        @change="savePreference(setSplitRatio($event))"
      />
    </div>

    <div class="flex items-center justify-between gap-2.5 py-1.5 border-t border-admin-border text-[13px] text-admin-fg">
      <span>{{ t('editor.quickSettings.fontSize') }}</span>
      <NumberStepper
        :model-value="fontSize"
        :min="10" :max="24"
        :show-reset="false"
        @update:model-value="savePreference(setFontSize($event ?? 13))"
      />
    </div>

    <div class="flex items-center justify-between gap-2.5 py-1.5 border-t border-admin-border text-[13px] text-admin-fg">
      <span>{{ t('editor.editorSettingsDialog.si.wordWrap.label') }}</span>
      <ToggleSwitch
        :model-value="wordWrap"
        :aria-label="t('editor.editorSettingsDialog.si.wordWrap.label')"
        @update:model-value="savePreference(setWordWrap($event))"
      />
    </div>

    <div class="flex items-center justify-between gap-2.5 py-1.5 border-t border-admin-border text-[13px] text-admin-fg">
      <span>{{ t('editor.editorSettingsDialog.si.vimMode.label') }}</span>
      <ToggleSwitch
        :model-value="vimModeOn"
        :aria-label="t('editor.editorSettingsDialog.si.vimMode.label')"
        @update:model-value="savePreference(setVimMode($event))"
      />
    </div>

    <div class="flex items-center justify-between gap-2.5 py-1.5 border-t border-admin-border text-[13px] text-admin-fg">
      <span>{{ t('editor.quickSettings.autosave') }}</span>
      <SegmentedControl
        :model-value="String(autosaveInterval)"
        :options="autosaveOptions"
        :aria-label="t('editor.quickSettings.autosave')"
        @update:model-value="savePreference(setAutosaveInterval(Number($event)))"
      />
    </div>

    <RouterLink
      to="/settings/editor"
      class="block mt-2.5 pt-2.5 border-t border-admin-border text-[12.5px] text-admin-accent no-underline hover:underline"
    >{{ t('editor.quickSettings.allSettingsLink') }}</RouterLink>
  </div>
</template>
