<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import type { ForwardLink } from '@/composables/useForwardLinks'
import EmptyState from '@/components/ui/EmptyState.vue'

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
    <EmptyState
      v-if="links.length === 0"
      compact
      data-testid="forward-links-empty"
    >
      {{ t('editor.metaRail.forwardLinks.empty') }}
    </EmptyState>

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
   All links appear resolved while the slug cache is empty. Not done yet:
   wiring knownSlugs, which activates the broken styles. */
.flink.broken {
  color: var(--admin-danger-text);
}
.flink.broken .flink-arrow {
  color: var(--admin-danger-text);
}
.flink.broken .flink-slug {
  text-decoration: underline dashed;
  text-underline-offset: 2px;
}
.flink.broken:hover {
  background: color-mix(in srgb, var(--admin-danger) 12%, var(--admin-surface));
  color: var(--admin-danger-text);
}
</style>
