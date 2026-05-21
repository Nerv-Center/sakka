<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { useEditorKind } from '@/composables/useEditorKind'
import { useEditorState } from '@/composables/useEditorState'
import { useCommandPalette } from '@/composables/useCommandPalette'

const props = defineProps<{
  space: string
  category: string
  slug: string
  savedAt: string
}>()

const emit = defineEmits<{
  navigate: [query: { space?: string; category?: string }]
  'navigate-space': []
}>()

const { t } = useI18n()
const { isNotesMode } = useEditorKind()
const { allSpaces } = useEditorState()
const { open: openPalette } = useCommandPalette()

/**
 * In notes mode, show the human-readable space name instead of the slug.
 * Falls back to the slug if the space is not found in allSpaces.
 */
const spaceCrumbLabel = computed(() => {
  if (!isNotesMode.value) return props.space
  const found = allSpaces.value.find(s => s.slug === props.space)
  return found?.name ?? props.space
})

function handleSpaceClick() {
  if (isNotesMode.value) {
    // Notes mode: clicking space navigates to the space root (new-note path)
    emit('navigate-space')
  } else {
    emit('navigate', { space: props.space })
  }
}
</script>

<template>
  <header class="top-bar">
    <nav class="crumb" aria-label="Workspace path">
      <button
        v-if="space"
        data-testid="top-bar-crumb-space"
        class="crumb-seg"
        @click="handleSpaceClick"
      >{{ spaceCrumbLabel }}</button>
      <span v-if="space && category" class="crumb-sep">/</span>
      <button
        v-if="category"
        data-testid="top-bar-crumb-category"
        class="crumb-seg"
        :class="{ 'crumb-noop': isNotesMode }"
        @click="!isNotesMode && emit('navigate', { space, category })"
      >{{ category }}</button>
      <span v-if="category && slug" class="crumb-sep">/</span>
      <span v-if="slug" class="crumb-seg crumb-current" data-testid="top-bar-crumb-slug">{{ slug }}</span>
    </nav>

    <div class="spacer"></div>

    <button
      type="button"
      class="search-wrap"
      data-testid="top-bar-search"
      :aria-label="t('editor.topBar.searchPlaceholder')"
      @click="openPalette"
    >
      <span class="i-carbon-search search-icon"></span>
      <span class="search-placeholder">{{ t('editor.topBar.searchPlaceholder') }}</span>
      <kbd class="search-kbd">Ctrl K</kbd>
    </button>

    <div class="spacer"></div>

    <span v-if="savedAt" class="saved-at" data-testid="top-bar-saved-at">{{ savedAt }}</span>
  </header>
</template>

<style scoped>
.top-bar {
  background: var(--admin-surface);
  border-bottom: 1px solid var(--admin-border);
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
  color: var(--admin-muted);
  letter-spacing: 0.1em;
  text-transform: uppercase;
  background: transparent;
  border: none;
  padding: 2px 6px;
  border-radius: 3px;
  cursor: pointer;
}
.crumb-seg:hover { background: var(--admin-accent-soft); color: var(--admin-accent); }
.crumb-current { cursor: default; color: var(--admin-muted); }
.crumb-current:hover { background: transparent; color: var(--admin-muted); }
.crumb-noop { cursor: default; }
.crumb-noop:hover { background: transparent; color: var(--admin-muted); }
.crumb-sep { color: var(--admin-border); font-family: 'JetBrains Mono', monospace; font-size: 10px; }
.spacer { flex: 1; }
.search-wrap {
  display: flex; align-items: center; gap: 6px;
  background: var(--admin-accent-soft);
  border: 1px solid var(--admin-border);
  border-radius: 14px;
  padding: 3px 10px;
  max-width: 320px;
  flex: 0 1 320px;
  cursor: pointer;
  font: inherit;
  text-align: left;
  color: var(--admin-muted);
  transition: background 0.12s, border-color 0.12s;
}
.search-wrap:hover {
  background: var(--admin-accent-soft);
  border-color: var(--admin-accent);
  color: var(--admin-fg);
}
.search-icon { font-size: 11px; color: var(--admin-muted); }
.search-placeholder {
  flex: 1;
  font-size: 11px;
  color: var(--admin-muted);
}
.search-kbd {
  background: var(--admin-surface);
  border: 1px solid var(--admin-border);
  border-radius: 2px;
  padding: 0 4px;
  font-family: 'JetBrains Mono', monospace;
  font-size: 9px;
  color: var(--admin-muted);
}
.saved-at {
  font-style: italic;
  color: var(--admin-muted);
  font-size: 11px;
}
</style>
