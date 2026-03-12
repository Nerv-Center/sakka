<script setup lang="ts">
const model = defineModel<string>({ required: true })

interface PresetInfo {
  slug: string
  name: string
  description: string
}

const presets: PresetInfo[] = [
  { slug: '',           name: 'Cards',      description: 'Grid of post cards' },
  { slug: 'magazine',   name: 'Magazine',    description: 'Hero feature + grid' },
  { slug: 'masonry',    name: 'Masonry',     description: 'Visual gallery' },
  { slug: 'list',       name: 'List',        description: 'Dense text list' },
  { slug: 'broadsheet', name: 'Broadsheet',  description: 'Newspaper layout' },
]
</script>

<template>
  <div class="layout-picker">
    <button
      v-for="preset in presets"
      :key="preset.slug"
      class="preset-card"
      :class="{ selected: model === preset.slug }"
      @click="model = preset.slug"
    >
      <!-- Wireframe diagram -->
      <div class="wireframe" :data-preset="preset.slug || 'cards'">
        <!-- Cards: 2x2 grid -->
        <template v-if="preset.slug === '' || preset.slug === 'cards'">
          <div class="wf-grid">
            <div class="wf-block"></div>
            <div class="wf-block"></div>
            <div class="wf-block"></div>
            <div class="wf-block"></div>
            <div class="wf-block"></div>
            <div class="wf-block"></div>
          </div>
        </template>

        <!-- Magazine: hero left + sidebar right, grid below -->
        <template v-else-if="preset.slug === 'magazine'">
          <div class="wf-magazine-top">
            <div class="wf-block wf-hero"></div>
            <div class="wf-sidebar-stack">
              <div class="wf-block"></div>
              <div class="wf-block"></div>
              <div class="wf-block"></div>
            </div>
          </div>
          <div class="wf-grid wf-grid-3">
            <div class="wf-block"></div>
            <div class="wf-block"></div>
            <div class="wf-block"></div>
          </div>
        </template>

        <!-- Masonry: staggered heights -->
        <template v-else-if="preset.slug === 'masonry'">
          <div class="wf-masonry">
            <div class="wf-masonry-col">
              <div class="wf-block" style="height: 55%"></div>
              <div class="wf-block" style="height: 35%"></div>
            </div>
            <div class="wf-masonry-col">
              <div class="wf-block" style="height: 35%"></div>
              <div class="wf-block" style="height: 55%"></div>
            </div>
            <div class="wf-masonry-col">
              <div class="wf-block" style="height: 45%"></div>
              <div class="wf-block" style="height: 45%"></div>
            </div>
          </div>
        </template>

        <!-- List: horizontal bars -->
        <template v-else-if="preset.slug === 'list'">
          <div class="wf-list">
            <div class="wf-bar"></div>
            <div class="wf-bar"></div>
            <div class="wf-bar"></div>
            <div class="wf-bar"></div>
            <div class="wf-bar"></div>
          </div>
        </template>

        <!-- Broadsheet: masthead + lead + columns -->
        <template v-else-if="preset.slug === 'broadsheet'">
          <div class="wf-masthead"></div>
          <div class="wf-magazine-top">
            <div class="wf-block wf-lead"></div>
            <div class="wf-sidebar-stack wf-sidebar-narrow">
              <div class="wf-block"></div>
              <div class="wf-block"></div>
            </div>
          </div>
          <div class="wf-columns">
            <div class="wf-col-line"></div>
            <div class="wf-col-line"></div>
            <div class="wf-col-line"></div>
          </div>
        </template>
      </div>

      <!-- Label -->
      <div class="preset-label">
        <span class="preset-name">{{ preset.name }}</span>
        <span class="preset-desc">{{ preset.description }}</span>
      </div>
    </button>
  </div>
</template>

<style scoped>
.layout-picker {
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

.preset-card:hover {
  border-color: #a5b4fc;
}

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

.wf-block {
  background: #d1d5db;
  border-radius: 2px;
  min-height: 0;
  flex: 1;
}

.selected .wf-block,
.selected .wf-bar,
.selected .wf-masthead,
.selected .wf-col-line {
  background: #a5b4fc;
}

/* Cards: 3-col grid */
.wf-grid {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 0.15rem;
  flex: 1;
}

.wf-grid-3 {
  flex: 0 0 30%;
}

/* Magazine: hero + sidebar */
.wf-magazine-top {
  display: flex;
  gap: 0.15rem;
  flex: 1;
}

.wf-hero {
  flex: 2;
}

.wf-sidebar-stack {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 0.15rem;
}

.wf-sidebar-narrow {
  flex: 0.8;
}

/* Masonry */
.wf-masonry {
  display: flex;
  gap: 0.15rem;
  flex: 1;
}

.wf-masonry-col {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 0.15rem;
}

/* List */
.wf-list {
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
  flex: 1;
  justify-content: center;
}

.wf-bar {
  height: 0.35rem;
  background: #d1d5db;
  border-radius: 1px;
  width: 85%;
}

.wf-bar:nth-child(2) { width: 70%; }
.wf-bar:nth-child(3) { width: 90%; }
.wf-bar:nth-child(4) { width: 60%; }
.wf-bar:nth-child(5) { width: 75%; }

/* Broadsheet */
.wf-masthead {
  height: 0.4rem;
  background: #d1d5db;
  border-radius: 1px;
  flex-shrink: 0;
}

.wf-lead {
  flex: 1.5;
}

.wf-columns {
  display: flex;
  gap: 0.15rem;
  flex: 0 0 25%;
}

.wf-col-line {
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

.selected .preset-name {
  color: #4338ca;
}

.preset-desc {
  font-size: 0.625rem;
  color: #9ca3af;
  line-height: 1.2;
}
</style>
