<script setup lang="ts">
import { useI18n } from 'vue-i18n'

defineProps<{ visible: boolean; top: number; left: number }>()
const emit = defineEmits<{ format: [id: 'bold' | 'italic' | 'strike' | 'code' | 'link'] }>()
const { t } = useI18n()
</script>

<template>
  <div
    v-if="visible"
    class="sel-bar"
    :style="{ top: `${top}px`, left: `${left}px` }"
    role="toolbar"
    :aria-label="t('editor.selectionBar.label')"
  >
    <button data-testid="selfmt-bold" :title="t('editor.toolbar.bold')" @click="emit('format', 'bold')">
      <strong>B</strong>
    </button>
    <button data-testid="selfmt-italic" :title="t('editor.toolbar.italic')" @click="emit('format', 'italic')">
      <em>I</em>
    </button>
    <button data-testid="selfmt-strike" :title="t('editor.toolbar.strike')" @click="emit('format', 'strike')">
      S
    </button>
    <button data-testid="selfmt-code" :title="t('editor.toolbar.code')" @click="emit('format', 'code')">
      &lt;/&gt;
    </button>
    <button data-testid="selfmt-link" :title="t('editor.toolbar.link')" @click="emit('format', 'link')">
      <span class="i-carbon-link"></span>
    </button>
  </div>
</template>

<style scoped>
.sel-bar {
  position: fixed;
  background: var(--admin-fg);
  color: var(--admin-bg);
  border-radius: 6px;
  padding: 3px 5px;
  display: flex;
  gap: 1px;
  box-shadow: 0 6px 20px rgba(0, 0, 0, 0.4);
  z-index: 100;
  transform: translateY(-100%) translateY(-8px);
}
.sel-bar button {
  background: transparent;
  border: none;
  color: var(--admin-bg);
  width: 26px;
  height: 26px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: 3px;
  cursor: pointer;
  font-size: 12px;
}
.sel-bar button:hover { background: rgba(255, 255, 255, 0.15); }
</style>
