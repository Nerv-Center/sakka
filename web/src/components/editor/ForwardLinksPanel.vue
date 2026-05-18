<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import type { ForwardLink } from '@/composables/useForwardLinks'

defineProps<{
  links: ForwardLink[]
}>()

const emit = defineEmits<{
  'navigate': [slug: string]
  'create-new': [slug: string]
}>()

const { t } = useI18n()

function handleClick(link: ForwardLink) {
  if (link.resolved) {
    emit('navigate', link.slug)
  } else {
    emit('create-new', link.slug)
  }
}
</script>

<template>
  <div class="forward-links-panel">
    <!-- Empty state -->
    <div
      v-if="links.length === 0"
      class="empty-state"
      data-testid="forward-links-empty"
    >
      {{ t('editor.metaRail.forwardLinks.empty') }}
    </div>

    <!-- Link list -->
    <button
      v-for="link in links"
      :key="link.slug"
      :data-testid="`forward-link-${link.slug}`"
      class="flink"
      :class="{ broken: !link.resolved }"
      @click="handleClick(link)"
    >
      <span class="flink-arrow" aria-hidden="true">→</span>
      <span class="flink-slug">{{ link.slug }}</span>
    </button>
  </div>
</template>

<style scoped>
.forward-links-panel {
  padding: 4px 0 10px;
}

.empty-state {
  padding: 10px 14px;
  font-size: 11.5px;
  color: var(--admin-muted);
}

.flink {
  display: flex;
  align-items: center;
  gap: 6px;
  width: 100%;
  text-align: left;
  padding: 4px 14px;
  border: none;
  background: transparent;
  cursor: pointer;
  font-size: 12px;
  color: var(--admin-muted);
  font-family: inherit;
  line-height: 1.4;
  transition: background-color 0.1s, color 0.1s;
}
.flink:hover {
  background: var(--admin-accent-soft);
  color: var(--admin-fg);
}

.flink-arrow {
  color: var(--admin-border);
  font-size: 11px;
  flex-shrink: 0;
}

.flink-slug {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

/* Broken (unresolved) link styling.
   In Phase 2 all links appear resolved because the slug cache is empty.
   The broken styles activate in Phase 3 when knownSlugs is wired. */
.flink.broken {
  color: #be4b4b;
}
.flink.broken .flink-arrow {
  color: #be4b4b;
}
.flink.broken .flink-slug {
  text-decoration: underline dashed;
  text-underline-offset: 2px;
}
.flink.broken:hover {
  background: #fef2f2;
  color: #be4b4b;
}
</style>
