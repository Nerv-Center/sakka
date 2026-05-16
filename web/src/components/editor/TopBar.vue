<script setup lang="ts">
import { useI18n } from 'vue-i18n'

defineProps<{
  space: string
  category: string
  slug: string
  savedAt: string
}>()

const emit = defineEmits<{
  navigate: [query: { space?: string; category?: string }]
}>()

const { t } = useI18n()
</script>

<template>
  <header class="top-bar">
    <nav class="crumb" aria-label="Workspace path">
      <button
        v-if="space"
        data-testid="top-bar-crumb-space"
        class="crumb-seg"
        @click="emit('navigate', { space })"
      >{{ space }}</button>
      <span v-if="space && category" class="crumb-sep">/</span>
      <button
        v-if="category"
        data-testid="top-bar-crumb-category"
        class="crumb-seg"
        @click="emit('navigate', { space, category })"
      >{{ category }}</button>
      <span v-if="category && slug" class="crumb-sep">/</span>
      <span v-if="slug" class="crumb-seg crumb-current" data-testid="top-bar-crumb-slug">{{ slug }}</span>
    </nav>

    <div class="spacer"></div>

    <div class="search-wrap" :title="t('editor.topBar.searchComingSoon')">
      <span class="i-carbon-search search-icon"></span>
      <input
        data-testid="top-bar-search"
        type="text"
        class="search-input"
        :placeholder="t('editor.topBar.searchPlaceholder')"
        disabled
        aria-label="Search (coming soon)"
      />
      <kbd class="search-kbd">Ctrl K</kbd>
    </div>

    <div class="spacer"></div>

    <span v-if="savedAt" class="saved-at" data-testid="top-bar-saved-at">{{ savedAt }}</span>
  </header>
</template>

<style scoped>
.top-bar {
  background: white;
  border-bottom: 1px solid #ece8db;
  padding: 6px 18px;
  display: flex;
  align-items: center;
  gap: 12px;
  font-family: ui-sans-serif, system-ui, sans-serif;
  font-size: 12px;
  height: 36px;
  flex-shrink: 0;
}
.crumb { display: flex; align-items: center; gap: 2px; }
.crumb-seg {
  font-family: 'JetBrains Mono', ui-monospace, monospace;
  font-size: 10px;
  color: #8a8675;
  letter-spacing: 0.1em;
  text-transform: uppercase;
  background: transparent;
  border: none;
  padding: 2px 6px;
  border-radius: 3px;
  cursor: pointer;
}
.crumb-seg:hover { background: #f5f3ec; color: #1e3d6f; }
.crumb-current { cursor: default; color: #5b6d8c; }
.crumb-current:hover { background: transparent; color: #5b6d8c; }
.crumb-sep { color: #d4c890; font-family: 'JetBrains Mono', monospace; font-size: 10px; }
.spacer { flex: 1; }
.search-wrap {
  display: flex; align-items: center; gap: 6px;
  background: #f5f3ec;
  border: 1px solid #e5dfce;
  border-radius: 14px;
  padding: 3px 10px;
  max-width: 320px;
  flex: 0 1 320px;
  cursor: not-allowed;
  opacity: 0.6;
}
.search-icon { font-size: 11px; color: #8a8675; }
.search-input {
  flex: 1;
  background: transparent;
  border: none;
  outline: none;
  font-size: 11px;
  color: #8a8675;
}
.search-kbd {
  background: white;
  border: 1px solid #d4c890;
  border-radius: 2px;
  padding: 0 4px;
  font-family: 'JetBrains Mono', monospace;
  font-size: 9px;
  color: #5b6d8c;
}
.saved-at {
  font-style: italic;
  color: #8a8675;
  font-size: 11px;
}
</style>
