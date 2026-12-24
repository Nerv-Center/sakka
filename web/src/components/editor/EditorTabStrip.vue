<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { EditorTab } from '@/composables/useEditorTabs'
import type { EditorSaveState, MissingReason } from '@/composables/useEditorSave'
import ReasonButton from './ReasonButton.vue'
import type { EditorPostStatus } from '@/composables/useEditorState'

const props = withDefaults(defineProps<{
  activeTab: EditorTab
  attachmentsCount: number
  versionsCount: number
  canSave: boolean
  /** The first thing the form lacks; shown as a tooltip on the save and publish buttons while they wait for it. */
  missingReason?: MissingReason | null
  isDirty: boolean
  saveState: EditorSaveState
  /** The save failed because the post had changed, so the button does not repeat it. */
  postChanged?: boolean
  postStatus: EditorPostStatus
  hasScheduledDate: boolean
  /** A publish time hides the post, and the user may publish it now or, without manual saves, give it another time. */
  canRelease?: boolean
  /** Autosave mode hides manual save/publish actions, except retry after a failure. */
  showSaveActions?: boolean
}>(), {
  showSaveActions: true,
})

const emit = defineEmits<{
  'change-tab': [tab: EditorTab]
  'save-draft': []
  'update': []
  'publish': []
  'schedule': []
}>()

const { t } = useI18n()

const saveLabel = computed(() => {
  if (props.saveState === 'error' && !props.postChanged) return t('editor.tabStrip.retry')
  return props.postStatus === 'draft'
    ? t('editor.tabStrip.saveDraft')
    : t('editor.tabStrip.save')
})

/** Saving and loading already say why in the status, so the buttons are off with no tooltip then. */
const actionPending = computed(() => props.saveState === 'saving' || props.saveState === 'loading')
const incompleteReason = computed(() => !actionPending.value && props.missingReason ? t(`editor.tabStrip.missing.${props.missingReason}`) : '')
const saveDisabled = computed(() => {
  if (!props.canSave || actionPending.value) return true
  if (props.postStatus !== 'draft' && !props.isDirty && props.saveState !== 'error') return true
  return false
})

const statusLabel = computed(() => t(`editor.tabStrip.${{
  loading: 'loading', saved: 'saved', dirty: 'unsaved', saving: 'saving', error: 'saveFailed',
}[props.saveState]}`))

// Visible on drafts, where the label flips to "Schedule" when a publish date
// has been set, and on a post that a publish time hides.
const showPublishBtn = computed(() => props.canRelease || (props.showSaveActions && props.postStatus === 'draft'))
const schedules = computed(() => props.hasScheduledDate && !props.canRelease)
const publishLabel = computed(() =>
  schedules.value ? t('editor.tabStrip.schedule') : t('editor.tabStrip.publishNow'),
)

function handleSave() {
  if (saveDisabled.value || incompleteReason.value) return
  if (props.postStatus === 'draft') emit('save-draft')
  else emit('update')
}

function handlePublish(action: 'publish' | 'schedule') {
  if (!props.canSave || actionPending.value || incompleteReason.value) return
  if (action === 'schedule') emit('schedule')
  else emit('publish')
}
</script>

<template>
  <div class="tab-strip" :class="{ releases: canRelease }">
    <div class="tabs" role="tablist">
      <button
        v-for="tab in (['editor', 'attachments', 'versions', 'settings'] as const)"
        :key="tab"
        :data-testid="`tab-${tab}`"
        role="tab"
        :aria-selected="activeTab === tab"
        :tabindex="activeTab === tab ? 0 : -1"
        class="tab"
        :class="{ active: activeTab === tab }"
        @click="emit('change-tab', tab)"
      >
        <span>{{ t(`editor.tabStrip.tabs.${tab}`) }}</span>
        <span v-if="tab === 'attachments' && attachmentsCount > 0" class="count">{{ attachmentsCount }}</span>
        <span v-if="tab === 'versions' && versionsCount > 0" class="count">{{ versionsCount }}</span>
      </button>

    </div>

    <div class="save-actions">
      <div v-if="$slots['view-switch']" class="view-switch"><slot name="view-switch" /></div>
      <span v-if="saveState !== 'loading'" data-testid="editor-save-status" class="save-status" :class="{ 'save-error': saveState === 'error' }" role="status" aria-atomic="true">
        <span v-if="saveState === 'saved'" class="i-carbon-checkmark" aria-hidden="true"></span>
        <span v-else-if="saveState === 'error'" class="i-carbon-warning-alt" aria-hidden="true"></span>
        <span v-else-if="saveState === 'saving'" class="i-carbon-renew animate-spin saving-icon" aria-hidden="true"></span>
        {{ statusLabel }}
      </span>

      <ReasonButton
        v-if="showSaveActions || saveState === 'error'"
        data-testid="tab-save-btn"
        class="save-btn"
        :class="{ 'save-btn-secondary': showPublishBtn && showSaveActions }"
        :disabled="saveDisabled && !incompleteReason"
        :reason="incompleteReason"
        @click="handleSave"
      >
        {{ saveLabel }}
      </ReasonButton>
      <ReasonButton
        v-if="canRelease && !showSaveActions"
        data-testid="tab-schedule-btn"
        class="save-btn save-btn-secondary"
        :disabled="actionPending || (!canSave && !incompleteReason)"
        :reason="incompleteReason"
        @click="handlePublish('schedule')"
      >
        {{ t('editor.tabStrip.schedule') }}
      </ReasonButton>
      <ReasonButton
        v-if="showPublishBtn"
        data-testid="tab-publish-btn"
        class="save-btn publish-btn"
        :disabled="actionPending || (!canSave && !incompleteReason)"
        :reason="incompleteReason"
        @click="handlePublish(schedules ? 'schedule' : 'publish')"
      >
        {{ publishLabel }}
      </ReasonButton>
    </div>
  </div>
</template>

<style scoped>
.tab-strip {
  background: var(--admin-surface);
  border-bottom: 1px solid var(--admin-border);
  padding: 0 48px 0 24px;
  display: flex;
  align-items: center;
  height: 38px;
  font-family: ui-sans-serif, system-ui, sans-serif;
  font-size: 11px;
  text-transform: uppercase;
  letter-spacing: 0.12em;
  flex-shrink: 0;
}
.tabs { display: flex; align-items: stretch; flex: 1; min-width: 0; height: 100%; overflow-x: auto; scrollbar-width: none; }
.tabs::-webkit-scrollbar { display: none; }
.save-actions { display: flex; align-items: center; gap: 12px; flex-shrink: 0; padding-left: 12px; }
.view-switch { display: none; }
.save-status { display: inline-flex; align-items: center; gap: 5px; color: var(--admin-fg); font-size: 12px; text-transform: none; letter-spacing: normal; white-space: nowrap; }
.save-status > span { width: 14px; height: 14px; flex-shrink: 0; }
.save-error { color: color-mix(in srgb, var(--admin-danger) 60%, var(--admin-fg)); }
.tab {
  background: transparent;
  border: none;
  padding: 11px 0;
  margin-right: 26px;
  flex-shrink: 0;
  color: var(--admin-muted);
  border-bottom: 2px solid transparent;
  cursor: pointer;
  font-size: 11px;
  text-transform: uppercase;
  letter-spacing: 0.12em;
  display: inline-flex;
  align-items: center;
  gap: 6px;
}
.tab.active {
  color: var(--admin-accent);
  border-bottom-color: var(--admin-accent);
  font-weight: 600;
}
/* The tab strip scrolls, which clips what overflows it, so the focus ring is drawn inside the tab. */
.tab:focus-visible { outline-offset: -2px; }
.tab .count {
  background: var(--admin-accent-soft);
  color: var(--admin-muted);
  border-radius: 8px;
  padding: 0 5px;
  font-size: 9px;
  text-transform: none;
  letter-spacing: 0;
}
.save-btn {
  background: var(--admin-accent);
  color: var(--admin-accent-fg);
  padding: 5px 14px;
  border: none;
  border-radius: 3px;
  font-size: 11px;
  font-weight: 600;
  cursor: pointer;
  text-transform: none;
  letter-spacing: 0;
  display: inline-flex;
  align-items: center;
  gap: 6px;
}
.save-btn:disabled, .save-btn[aria-disabled="true"] { background: var(--admin-accent-soft); color: var(--admin-muted); cursor: not-allowed; }
/* When a Publish button is present, the Save button becomes the secondary
   action — white with an outline so Publish reads as the primary action. */
.save-btn-secondary {
  background: var(--admin-surface);
  color: var(--admin-accent);
  border: 1px solid var(--admin-border);
  padding: 4px 12px;
}
.save-btn-secondary:disabled, .save-btn-secondary[aria-disabled="true"] { background: var(--admin-accent-soft); color: var(--admin-muted); border-color: var(--admin-border); }
@media (min-width: 700px) {
  .releases { height: auto; min-height: 38px; flex-wrap: wrap; }
  .releases .tabs { flex: 1 1 auto; max-width: 100%; height: 38px; }
  .releases .save-actions { flex: 0 1 auto; flex-wrap: wrap; justify-content: flex-end; min-height: 38px; margin-left: auto; }
}
@media (max-width: 699px) {
  .tab-strip { height: auto; flex-wrap: wrap; padding: 0; }
  .tabs { flex: 1 0 100%; height: 44px; padding-inline: 12px; box-sizing: border-box; }
  .tab { min-height: 44px; margin-right: 20px; letter-spacing: 0.04em; }
  .save-actions {
    width: 100%; min-height: 52px; box-sizing: border-box;
    padding: 4px 12px; gap: 8px; flex-wrap: wrap; justify-content: flex-end;
    border-top: 1px solid var(--admin-border);
  }
  .view-switch { display: flex; margin-right: auto; }
  .save-btn { min-height: 44px; padding-inline: 10px; }
  .save-status:not(.save-error) {
    position: absolute; width: 1px; height: 1px; padding: 0; overflow: hidden;
    clip-path: inset(50%); white-space: nowrap;
  }
  .save-error { flex: 1 0 100%; }
}
@media (prefers-reduced-motion: reduce) {
  .saving-icon { animation: none; }
}
</style>
