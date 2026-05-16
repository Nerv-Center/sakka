<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { EditorTab } from '@/composables/useEditorTabs'

const props = defineProps<{
  activeTab: EditorTab
  attachmentsCount: number
  versionsCount: number
  canSave: boolean
  isDirty: boolean
  saving: boolean
  postStatus: 'draft' | 'scheduled' | 'published'
}>()

const emit = defineEmits<{
  'change-tab': [tab: EditorTab]
  'save-draft': []
  'update': []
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

function handleSave() {
  if (saveDisabled.value) return
  if (props.postStatus === 'draft') emit('save-draft')
  else emit('update')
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
      data-testid="tab-save-btn"
      class="save-btn"
      :disabled="saveDisabled"
      @click="handleSave"
    >
      <span v-if="saving" class="i-carbon-renew animate-spin"></span>
      {{ saveLabel }}
    </button>
  </div>
</template>

<style scoped>
.tab-strip {
  background: white;
  border-bottom: 1px solid #ece8db;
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
  color: #8a8675;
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
  color: #1e3d6f;
  border-bottom-color: #1e3d6f;
  font-weight: 600;
}
.tab .count {
  background: #f5f3ec;
  color: #5b6d8c;
  border-radius: 8px;
  padding: 0 5px;
  font-size: 9px;
  text-transform: none;
  letter-spacing: 0;
}
.spacer { flex: 1; }
.save-btn {
  background: #1e3d6f;
  color: white;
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
</style>
