<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { EditorTab } from '@/composables/useEditorTabs'

const props = withDefaults(defineProps<{
  activeTab: EditorTab
  attachmentsCount: number
  versionsCount: number
  canSave: boolean
  isDirty: boolean
  saving: boolean
  postStatus: 'draft' | 'scheduled' | 'published'
  hasScheduledDate: boolean
  /** When false (notes mode), hides the Save / Publish buttons since autosave handles persistence. */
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
  if (props.saving) return t('editor.tabStrip.saving')
  return props.postStatus === 'draft'
    ? t('editor.tabStrip.saveDraft')
    : t('editor.tabStrip.save')
})

const saveDisabled = computed(() => {
  if (!props.canSave) return true
  if (props.postStatus !== 'draft' && !props.isDirty) return true
  return false
})

// Secondary action button: visible on drafts only. Label flips to "Schedule"
// when a publish date has been set; otherwise "Publish now".
const showPublishBtn = computed(() => props.postStatus === 'draft')
const publishLabel = computed(() =>
  props.hasScheduledDate ? t('editor.tabStrip.schedule') : t('editor.tabStrip.publishNow'),
)

function handleSave() {
  if (saveDisabled.value) return
  if (props.postStatus === 'draft') emit('save-draft')
  else emit('update')
}

function handlePublish() {
  if (!props.canSave) return
  if (props.hasScheduledDate) emit('schedule')
  else emit('publish')
}
</script>

<template>
  <div class="tab-strip" role="tablist">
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

    <div class="spacer"></div>

    <button
      v-if="showSaveActions"
      data-testid="tab-save-btn"
      class="save-btn"
      :class="{ 'save-btn-secondary': showPublishBtn }"
      :disabled="saveDisabled"
      @click="handleSave"
    >
      <span v-if="saving" class="i-carbon-renew animate-spin"></span>
      {{ saveLabel }}
    </button>
    <button
      v-if="showSaveActions && showPublishBtn"
      data-testid="tab-publish-btn"
      class="save-btn publish-btn"
      :disabled="!canSave"
      @click="handlePublish"
    >
      {{ publishLabel }}
    </button>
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
.tab {
  background: transparent;
  border: none;
  padding: 11px 0;
  margin-right: 26px;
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
.tab .count {
  background: var(--admin-accent-soft);
  color: var(--admin-muted);
  border-radius: 8px;
  padding: 0 5px;
  font-size: 9px;
  text-transform: none;
  letter-spacing: 0;
}
.spacer { flex: 1; }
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
.save-btn:disabled { background: #c0bba8; cursor: not-allowed; }
/* When a Publish button is present, the Save button becomes the secondary
   action — white with an outline so Publish reads as the primary action. */
.save-btn-secondary {
  background: var(--admin-surface);
  color: var(--admin-accent);
  border: 1px solid var(--admin-border);
  padding: 4px 12px;
}
.save-btn-secondary:disabled { background: var(--admin-accent-soft); color: #c0bba8; border-color: var(--admin-border); }
.publish-btn { margin-left: 8px; }
</style>
