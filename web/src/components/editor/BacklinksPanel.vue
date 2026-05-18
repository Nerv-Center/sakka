<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import type { BacklinkRef } from '@/api/types'
import { highlightWikilink } from '@/utils/highlight-wikilink'

const props = defineProps<{
  backlinks: BacklinkRef[]
  loading?: boolean
  error?: string | null
  /** The current post's slug — used to bold the wikilink cite within snippets. */
  currentSlug: string
}>()

const emit = defineEmits<{
  'navigate': [slug: string, categorySlug: string]
  'retry': []
}>()

const { t } = useI18n()
</script>

<template>
  <div class="backlinks-panel">
    <!-- Loading: 3 skeleton rows -->
    <template v-if="loading">
      <div
        v-for="i in 3"
        :key="i"
        class="skeleton-row"
        data-testid="backlinks-skeleton"
        aria-hidden="true"
      >
        <div class="skeleton-title pulse" />
        <div class="skeleton-snippet pulse" />
      </div>
    </template>

    <!-- Error state -->
    <div v-else-if="error" class="error-state" data-testid="backlinks-error">
      <span class="error-text">{{ t('editor.metaRail.backlinks.error') }}</span>
      <button
        class="retry-btn"
        data-testid="backlinks-retry"
        @click="emit('retry')"
      >{{ t('editor.metaRail.backlinks.retry') }}</button>
    </div>

    <!-- Empty state -->
    <div
      v-else-if="backlinks.length === 0"
      class="empty-state"
      data-testid="backlinks-empty"
    >
      {{ t('editor.metaRail.backlinks.empty') }}
    </div>

    <!-- Backlink list -->
    <template v-else>
      <button
        v-for="bl in backlinks"
        :key="bl.slug"
        :data-testid="`backlink-row-${bl.slug}`"
        class="backlink-row"
        @click="emit('navigate', bl.slug, bl.category_slug)"
      >
        <div class="backlink-title">{{ bl.title }}</div>
        <div
          v-if="bl.context_snippet"
          class="backlink-snippet"
          v-html="highlightWikilink(bl.context_snippet, currentSlug)"
        />
      </button>
    </template>
  </div>
</template>

<style scoped>
.backlinks-panel {
  padding: 4px 0 10px;
}

/* ── Skeleton ─────────────────────────────────────────────────────── */
.skeleton-row {
  padding: 6px 14px;
  display: flex;
  flex-direction: column;
  gap: 5px;
}
.skeleton-title {
  height: 11px;
  width: 60%;
  border-radius: 3px;
  background: var(--admin-border);
}
.skeleton-snippet {
  height: 9px;
  width: 85%;
  border-radius: 3px;
  background: var(--admin-border);
}
.pulse {
  animation: skelPulse 1.4s ease-in-out infinite;
}
@keyframes skelPulse {
  0%, 100% { opacity: 1; }
  50%       { opacity: 0.45; }
}

/* ── States ───────────────────────────────────────────────────────── */
.error-state {
  padding: 10px 14px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.error-text {
  font-size: 11.5px;
  color: var(--admin-muted);
}
.retry-btn {
  background: transparent;
  border: 1px solid var(--admin-border);
  border-radius: 4px;
  padding: 3px 10px;
  font-size: 11px;
  color: var(--admin-accent);
  cursor: pointer;
  width: fit-content;
  transition: background-color 0.12s;
}
.retry-btn:hover {
  background: var(--admin-accent-soft);
}

.empty-state {
  padding: 10px 14px;
  font-size: 11.5px;
  color: var(--admin-muted);
}

/* ── Row ──────────────────────────────────────────────────────────── */
.backlink-row {
  display: block;
  width: 100%;
  text-align: left;
  padding: 6px 14px;
  border: none;
  border-left: 2px solid transparent;
  background: transparent;
  cursor: pointer;
  transition: background-color 0.1s;
  font-family: inherit;
}
.backlink-row:hover {
  background: var(--admin-accent-soft);
}

.backlink-title {
  font-size: 12px;
  font-weight: 500;
  color: var(--admin-fg);
  line-height: 1.3;
  margin-bottom: 2px;
}

.backlink-snippet {
  font-size: 11px;
  color: var(--admin-muted);
  line-height: 1.4;
}

/* Wikilink highlight inside snippet */
.backlink-snippet :deep(mark) {
  color: var(--admin-accent-text, var(--admin-accent));
  background: var(--admin-accent-soft);
  padding: 0 2px;
  font-weight: 500;
  font-style: normal;
}
</style>
