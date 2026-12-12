<script setup lang="ts">
import { useI18n } from 'vue-i18n'
defineProps<{ modelValue: 'controls' | 'preview' }>()
const emit = defineEmits<{ 'update:modelValue': [value: 'controls' | 'preview'] }>()
const { t } = useI18n()
</script>

<template>
  <div class="editor-view-switch" role="group" :aria-label="t('ui.editorView.label')">
    <button v-for="view in (['controls', 'preview'] as const)" :key="view" type="button" :aria-pressed="modelValue === view" @click="emit('update:modelValue', view)">
      <span :class="view === 'controls' ? 'i-carbon-settings-adjust' : 'i-carbon-view'" aria-hidden="true" />
      {{ t(`ui.editorView.${view}`) }}
    </button>
  </div>
</template>

<style scoped>
.editor-view-switch { display: flex; flex: 0 0 auto; padding: .375rem .75rem; gap: .375rem; border-bottom: 1px solid var(--admin-border); background: var(--admin-surface); }
button { display: flex; align-items: center; justify-content: center; gap: .5rem; flex: 1; min-width: 0; min-height: 2.75rem; border: 1px solid transparent; border-radius: .375rem; background: transparent; color: var(--admin-muted); font: inherit; font-size: .8125rem; cursor: pointer; }
button[aria-pressed="true"] { border-color: var(--admin-border); background: var(--admin-accent-soft); color: var(--admin-accent-text); font-weight: 600; }
button:hover { background: var(--admin-accent-soft); }
button:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: -2px; }
</style>
