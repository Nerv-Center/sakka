<script setup lang="ts">
/**
 * The editor's fast-path settings surface (mockups/settings-shell-ia.html
 * state 3) — the left rail's gear button opens this instead of the old
 * 762-line EditorSettingsDialog. Six most-touched controls, all bound
 * directly to useEditorPrefs()'s reactive singleton (same state the full
 * /settings/editor page reads/writes), plus a link out to that page for
 * everything else.
 *
 * Teleported to body and positioned from the trigger button's
 * getBoundingClientRect(), clamped to stay on-screen — same shape as
 * ImageEditPopover's top/left props + clamped computed style.
 */
import { ref, computed, onMounted, onBeforeUnmount } from 'vue'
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
   *  (top, right + gap). Clamped below so the popover never overflows. */
  top: number
  left: number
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
// (see EditorSettingsPage.vue) so reopening the popover re-syncs against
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

// --- Position, clamped to viewport (mirrors ImageEditPopover) ---
const POPOVER_WIDTH = 280
const ESTIMATED_HEIGHT = 420
const clampedTop = computed(() => Math.max(8, Math.min(props.top, (typeof window !== 'undefined' ? window.innerHeight : 800) - ESTIMATED_HEIGHT - 8)))
const clampedLeft = computed(() => Math.max(8, Math.min(props.left, (typeof window !== 'undefined' ? window.innerWidth : 600) - POPOVER_WIDTH - 8)))

// --- Dismiss: Escape or a click outside the popover ---
// Outside-detection listens on 'click', not 'mousedown': the trigger (left
// rail gear button) lives outside this Teleported subtree, so re-clicking
// it while open both (a) closes via this handler and (b) fires the
// trigger's own toggle handler on the same event. Using the same event
// type for both means the DOM's deterministic target-then-bubble order
// resolves them once, consistently, within a single dispatch. A mousedown
// listener would race a later 'click'-driven toggle and immediately
// reopen the popover it just closed — don't swap this back to mousedown.
//
// The click listener attach is deferred one macrotask. The click that OPENS
// the popover is still mid-dispatch when Vue mounts this component (the
// scheduler flushes on the microtask checkpoint between listener
// invocations), so a listener attached synchronously here still receives
// that same click's bubble at document level — target is the gear, outside
// the popover — and self-closes it on open. A macrotask boundary is after
// the entire dispatch by definition, so the opening click can never be seen.
const popoverRef = ref<HTMLElement | null>(null)
let clickAttachTimer: number | undefined
function handleClickOutside(e: MouseEvent) {
  if (popoverRef.value && !popoverRef.value.contains(e.target as Node)) emit('close')
}
function handleKeydown(e: KeyboardEvent) {
  if (e.key === 'Escape') emit('close')
}
onMounted(() => {
  clickAttachTimer = window.setTimeout(() => {
    document.addEventListener('click', handleClickOutside)
  }, 0)
  document.addEventListener('keydown', handleKeydown)
})
onBeforeUnmount(() => {
  window.clearTimeout(clickAttachTimer)
  document.removeEventListener('click', handleClickOutside)
  document.removeEventListener('keydown', handleKeydown)
})
</script>

<template>
  <Teleport to="body">
    <div
      ref="popoverRef"
      data-testid="quick-settings-popover"
      class="fixed z-[9999] w-[280px] bg-admin-surface border border-admin-border rounded-xl shadow-xl p-3.5"
      :style="{ top: clampedTop + 'px', left: clampedLeft + 'px' }"
      role="dialog"
      :aria-label="t('editor.quickSettings.heading')"
    >
      <h4 class="text-[10.5px] font-semibold tracking-[0.14em] uppercase text-admin-muted mb-2.5">{{ t('editor.quickSettings.heading') }}</h4>
      <p v-if="saveError" class="text-xs text-admin-danger mb-2" role="alert">{{ saveError }}</p>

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
  </Teleport>
</template>
