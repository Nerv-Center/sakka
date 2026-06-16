<script setup lang="ts">
import { computed } from 'vue'

const props = defineProps<{
  modelValue: string
  styleKey?: string
}>()

const emit = defineEmits<{ 'update:modelValue': [string] }>()

const selectorLabel = computed(() => `.space-card--${props.styleKey || 'mycard'}`)
</script>

<template>
  <div class="card-css-editor">
    <div class="cce-header">
      <code class="cce-selector">{{ selectorLabel }}</code>
      <span class="cce-hint">{ … }</span>
    </div>
    <textarea
      data-testid="card-css"
      :value="modelValue"
      spellcheck="false"
      rows="16"
      class="cce-textarea"
      @input="emit('update:modelValue', ($event.target as HTMLTextAreaElement).value)"
    />
  </div>
</template>

<style scoped>
.card-css-editor { display: flex; flex-direction: column; gap: 0.375rem; }
.cce-header { display: flex; align-items: baseline; gap: 0.5rem; }
.cce-selector { font-family: monospace; font-size: 0.85em; }
.cce-hint { color: var(--admin-text-muted, #888); font-family: monospace; font-size: 0.85em; }
.cce-textarea {
  width: 100%;
  box-sizing: border-box;
  font-family: monospace;
  font-size: 0.85em;
  resize: vertical;
}
</style>
