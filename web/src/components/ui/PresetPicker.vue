<script setup lang="ts">
import type { Component } from 'vue'

export interface PresetDef {
  slug: string
  name: string
  description?: string
  diagram: Component
}

const model = defineModel<string>({ required: true })

defineProps<{
  presets: PresetDef[]
  /** Number of columns in the grid. Defaults to auto-fill. */
  columns?: number
}>()
</script>

<template>
  <div
    class="preset-picker"
    :style="columns ? { gridTemplateColumns: `repeat(${columns}, 1fr)` } : undefined"
  >
    <button
      v-for="preset in presets"
      :key="preset.slug"
      class="preset-card"
      :class="{ selected: model === preset.slug }"
      @click="model = preset.slug"
    >
      <div class="wireframe">
        <component :is="preset.diagram" />
      </div>
      <div class="preset-label">
        <span class="preset-name">{{ preset.name }}</span>
        <span v-if="preset.description" class="preset-desc">{{ preset.description }}</span>
      </div>
    </button>
  </div>
</template>

<style scoped>
.preset-picker {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(8rem, 1fr));
  gap: 0.5rem;
}

.preset-card {
  display: flex;
  flex-direction: column;
  align-items: stretch;
  gap: 0.375rem;
  padding: 0.5rem;
  border: 2px solid var(--c-border, #e5e7eb);
  border-radius: 0.5rem;
  background: var(--c-bg, #fff);
  cursor: pointer;
  transition: border-color 0.15s, box-shadow 0.15s;
}
.preset-card:hover { border-color: #a5b4fc; }
.preset-card.selected {
  border-color: #6366f1;
  box-shadow: 0 0 0 1px #6366f1;
}

/* Wireframe container */
.wireframe {
  aspect-ratio: 4 / 3;
  background: #f9fafb;
  border-radius: 0.25rem;
  padding: 0.375rem;
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
  overflow: hidden;
}

/* Shared wireframe primitives — inherited by diagram components */
.wireframe :deep(.wf-block) {
  background: #d1d5db;
  border-radius: 2px;
  min-height: 0;
  flex: 1;
}
.selected .wireframe :deep(.wf-block),
.selected .wireframe :deep(.wf-bar),
.selected .wireframe :deep(.wf-masthead),
.selected .wireframe :deep(.wf-col-line) {
  background: #a5b4fc;
}

/* Grid */
.wireframe :deep(.wf-grid) {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 0.15rem;
  flex: 1;
}
.wireframe :deep(.wf-grid-3) { flex: 0 0 30%; }

/* Magazine top */
.wireframe :deep(.wf-magazine-top) {
  display: flex;
  gap: 0.15rem;
  flex: 1;
}
.wireframe :deep(.wf-hero) { flex: 2; }
.wireframe :deep(.wf-sidebar-stack) {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 0.15rem;
}
.wireframe :deep(.wf-sidebar-narrow) { flex: 0.8; }

/* Masonry */
.wireframe :deep(.wf-masonry) {
  display: flex;
  gap: 0.15rem;
  flex: 1;
}
.wireframe :deep(.wf-masonry-col) {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 0.15rem;
}

/* List */
.wireframe :deep(.wf-list) {
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
  flex: 1;
  justify-content: center;
}
.wireframe :deep(.wf-bar) {
  height: 0.35rem;
  background: #d1d5db;
  border-radius: 1px;
  width: 85%;
}
.wireframe :deep(.wf-bar:nth-child(2)) { width: 70%; }
.wireframe :deep(.wf-bar:nth-child(3)) { width: 90%; }
.wireframe :deep(.wf-bar:nth-child(4)) { width: 60%; }
.wireframe :deep(.wf-bar:nth-child(5)) { width: 75%; }

/* Broadsheet */
.wireframe :deep(.wf-masthead) {
  height: 0.4rem;
  background: #d1d5db;
  border-radius: 1px;
  flex-shrink: 0;
}
.wireframe :deep(.wf-lead) { flex: 1.5; }
.wireframe :deep(.wf-columns) {
  display: flex;
  gap: 0.15rem;
  flex: 0 0 25%;
}
.wireframe :deep(.wf-col-line) {
  flex: 1;
  background: #d1d5db;
  border-radius: 1px;
}

/* Labels */
.preset-label {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 0;
  padding: 0 0.125rem;
}
.preset-name {
  font-size: 0.75rem;
  font-weight: 600;
  color: #374151;
}
.selected .preset-name { color: #4338ca; }
.preset-desc {
  font-size: 0.625rem;
  color: #9ca3af;
  line-height: 1.2;
}
</style>
