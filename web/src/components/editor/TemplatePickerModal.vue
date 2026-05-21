<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import EditorDialog from '@/components/ui/EditorDialog.vue'
import type { NoteTemplate } from '@/composables/useTemplates'

defineProps<{
  templates: NoteTemplate[]
}>()

const emit = defineEmits<{
  select: [body: string]
  close: []
}>()

const { t } = useI18n()

function pick(body: string) {
  emit('select', body)
}
</script>

<template>
  <EditorDialog :title="t('templates.picker.title')" @close="emit('close')">
    <ul class="template-list">
      <!-- Blank note option always at top -->
      <li>
        <button
          class="template-item"
          data-testid="template-blank"
          @click="pick('')"
        >
          <div class="template-icon i-carbon-document-blank" />
          <span class="template-label">{{ t('templates.picker.blank') }}</span>
        </button>
      </li>
      <li v-for="tpl in templates" :key="tpl.slug">
        <button
          class="template-item"
          :data-testid="`template-${tpl.slug}`"
          @click="pick(tpl.body)"
        >
          <div class="template-icon i-carbon-template" />
          <span class="template-label">{{ tpl.title }}</span>
        </button>
      </li>
    </ul>
  </EditorDialog>
</template>

<style scoped>
.template-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.template-item {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 10px 8px;
  border: none;
  border-radius: 7px;
  background: transparent;
  text-align: left;
  cursor: pointer;
  font-size: 13px;
  color: var(--admin-fg, #1f2937);
  transition: background 0.1s;
}

.template-item:hover {
  background: var(--admin-accent-soft, #eef2ff);
}

.template-icon {
  font-size: 16px;
  color: var(--admin-muted, #9ca3af);
  flex-shrink: 0;
}

.template-label {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
