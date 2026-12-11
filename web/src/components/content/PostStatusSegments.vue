<script setup lang="ts">
import { usePostPageI18n } from '../../composables/usePostPageI18n'

/**
 * The published pill's look: "Published", joined by "Changes not published" while `changes`; `chevron` when it opens a popover.
 */
defineProps<{ changes: boolean; chevron?: boolean }>()
const { t } = usePostPageI18n()
</script>

<template>
  <span class="status-pill" :class="{ 'has-changes': changes }">
    <span class="segment published"><span class="dot" aria-hidden="true"></span>{{ t('postStatus.published') }}</span> <span v-if="changes" class="segment changes"><span class="dot" aria-hidden="true"></span>{{ t('postStatus.changes') }}</span>
    <span v-if="chevron" class="chevron" aria-hidden="true"><span class="i-carbon-chevron-down"></span></span>
  </span>
</template>

<style scoped>
.status-pill { display: inline-flex; align-items: stretch; border: 1px solid color-mix(in srgb, var(--admin-success) 45%, transparent); border-radius: 999px; overflow: hidden; background: var(--admin-surface);
  color: var(--admin-fg); font: 500 12px/1.4 ui-sans-serif, system-ui, sans-serif; letter-spacing: 0; text-transform: none; white-space: nowrap; }
.status-pill.has-changes { border-color: color-mix(in srgb, var(--admin-warning) 55%, transparent); }
.segment { display: inline-flex; align-items: center; gap: 5px; padding: 3px 9px; }
.dot { width: 6px; height: 6px; border-radius: 50%; background: currentColor; flex: none; }
.published { background: color-mix(in srgb, var(--admin-success) 15%, transparent); color: var(--admin-success-text); }
.changes { border-left: 1px solid color-mix(in srgb, var(--admin-warning) 50%, transparent); background: color-mix(in srgb, var(--admin-warning) 12%, transparent); color: var(--admin-fg); }
.changes .dot { background: var(--admin-warning); }
.chevron { display: inline-flex; align-items: center; padding: 0 7px 0 2px; background: color-mix(in srgb, var(--admin-warning) 12%, transparent); color: var(--admin-muted); }
.chevron > span { width: 12px; height: 12px; }
.status-pill:not(.has-changes) .chevron { background: color-mix(in srgb, var(--admin-success) 15%, transparent); color: var(--admin-success-text); }
[aria-expanded='true'] .status-pill { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
</style>
