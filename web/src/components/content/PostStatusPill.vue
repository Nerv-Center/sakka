<script setup lang="ts">
import type { PostStatus } from '../../api/generated'
import { usePostPageI18n } from '../../composables/usePostPageI18n'
import { formatDateTime, formatRelative } from '../../utils/time-format'
import AnchoredPanel from '../ui/AnchoredPanel.vue'
import Badge from '../ui/Badge.vue'

/**
 * A post's publication state. A published post shows one pill, with a second segment while its saved
 * draft differs from the live post; with `interactive` the pill opens what is live and the draft actions.
 */
withDefaults(defineProps<{ status: PostStatus; interactive?: boolean }>(), { interactive: false })
const emit = defineEmits<{ view: []; discard: []; publish: [] }>()
// Dates follow the reader's regional format; relative times are words, so they follow the page language.
const { t, locale } = usePostPageI18n()
</script>

<template>
  <template v-if="status.state === 'published'">
    <AnchoredPanel v-if="interactive" :label="t('postStatus.label')" bare align="start">
      <template #trigger>
        <span class="status-pill" :class="{ 'has-changes': status.draftDiffers }">
          <span class="segment published"><span class="dot" aria-hidden="true"></span>{{ t('postStatus.published') }}</span> <span v-if="status.draftDiffers" class="segment changes"><span class="dot" aria-hidden="true"></span>{{ t('postStatus.changes') }}</span>
          <span class="chevron" aria-hidden="true"><span class="i-carbon-chevron-down"></span></span>
        </span>
      </template>
      <template #default="{ close }">
        <div class="status-popover">
          <dl>
            <div v-if="status.live"><dt>{{ t('postStatus.live') }}</dt><dd>{{ status.live.publishedBy
              ? t('postStatus.publishedBy', { when: formatDateTime(status.live.publishedAt), name: status.live.publishedBy.name })
              : t('postStatus.publishedAt', { when: formatDateTime(status.live.publishedAt) }) }}</dd></div>
            <div v-if="status.draftSavedAt !== null"><dt>{{ t('postStatus.draftLine') }}</dt><dd>{{ t('postStatus.savedAt', { when: formatRelative(status.draftSavedAt, Date.now(), locale) }) }}</dd></div>
          </dl>
          <div v-if="status.draftDiffers" class="status-actions">
            <button type="button" @click="close(); emit('view')">{{ t('postStatus.view') }}</button>
            <button type="button" @click="close(); emit('discard')">{{ t('postStatus.discard') }}</button>
            <button type="button" class="primary" @click="close(); emit('publish')">{{ t('postStatus.publish') }}</button>
          </div>
        </div>
      </template>
    </AnchoredPanel>
    <span v-else class="status-pill" :class="{ 'has-changes': status.draftDiffers }">
      <span class="segment published"><span class="dot" aria-hidden="true"></span>{{ t('postStatus.published') }}</span> <span v-if="status.draftDiffers" class="segment changes"><span class="dot" aria-hidden="true"></span>{{ t('postStatus.changes') }}</span>
    </span>
  </template>
  <Badge v-else-if="status.state === 'scheduled' && status.scheduledFor" variant="scheduled" dot>{{ t('postStatus.scheduled', { when: formatDateTime(status.scheduledFor) }) }}</Badge>
  <Badge v-else variant="draft" dot>{{ t('postStatus.draft') }}</Badge>
</template>

<style scoped>
.status-pill { display: inline-flex; align-items: stretch; border: 1px solid color-mix(in srgb, var(--admin-success) 45%, transparent); border-radius: 999px; overflow: hidden; background: var(--admin-surface);
  color: var(--admin-fg); font: 500 12px/1.4 ui-sans-serif, system-ui, sans-serif; letter-spacing: 0; text-transform: none; white-space: nowrap; }
.status-pill.has-changes { border-color: color-mix(in srgb, var(--admin-warning) 55%, transparent); }
.segment { display: inline-flex; align-items: center; gap: 5px; padding: 3px 9px; }
.dot { width: 6px; height: 6px; border-radius: 50%; background: currentColor; flex: none; }
.published { background: color-mix(in srgb, var(--admin-success) 15%, transparent); color: var(--admin-success); }
.changes { border-left: 1px solid color-mix(in srgb, var(--admin-warning) 50%, transparent); background: color-mix(in srgb, var(--admin-warning) 12%, transparent); color: var(--admin-fg); }
.changes .dot { background: var(--admin-warning); }
.chevron { display: inline-flex; align-items: center; padding: 0 7px 0 2px; background: color-mix(in srgb, var(--admin-warning) 12%, transparent); color: var(--admin-muted); }
.chevron > span { width: 12px; height: 12px; }
.status-pill:not(.has-changes) .chevron { background: color-mix(in srgb, var(--admin-success) 15%, transparent); color: var(--admin-success); }
[aria-expanded='true'] .status-pill { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
.status-popover { box-sizing: border-box; width: min(400px, calc(100vw - 30px)); padding: 8px 10px; font: 13px/1.5 ui-sans-serif, system-ui, sans-serif; white-space: normal; }
.status-popover dl { display: grid; gap: 6px; margin: 0; }
.status-popover dl > div { display: grid; grid-template-columns: 44px 1fr; gap: 8px; }
.status-popover dt { color: var(--admin-muted); }
.status-popover dd { margin: 0; }
.status-actions { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 14px; padding-top: 12px; border-top: 1px solid var(--admin-border); }
.status-actions button { display: inline-flex; align-items: center; justify-content: center; min-height: 32px; padding: 4px 11px; border: 1px solid var(--admin-control-border); border-radius: 4px; background: var(--admin-bg); color: var(--admin-fg); font: inherit; font-size: 12px; cursor: pointer; }
.status-actions .primary { margin-left: auto; border-color: var(--admin-accent); background: var(--admin-accent); color: var(--admin-accent-fg); }
@media (max-width: 700px) { .status-actions button { min-height: 44px; } }
</style>
