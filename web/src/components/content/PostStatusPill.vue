<script setup lang="ts">
import { computed } from 'vue'
import type { PostStatus } from '../../api/generated'
import { usePostPageI18n } from '../../composables/usePostPageI18n'
import { useScheduleBlockedLabel } from '../../composables/useScheduleBlockedLabel'
import { formatDateTime, formatRelative } from '../../utils/time-format'
import AnchoredPanel from '../ui/AnchoredPanel.vue'
import Badge from '../ui/Badge.vue'
import PostStatusSegments from './PostStatusSegments.vue'

/**
 * A post's publication state. In a list a published post shows a Published badge, with a second badge while its saved
 * draft differs from the live post. With `interactive` (the editor) it is one pill with a second segment, which opens
 * what is live and the draft actions.
 */
const props = withDefaults(defineProps<{ status: PostStatus; interactive?: boolean; busy?: boolean }>(), { interactive: false, busy: false })
const emit = defineEmits<{ view: []; discard: []; publish: [] }>()
const i18n = usePostPageI18n()
const { t, dateLocale } = i18n
const scheduleBlockedLabel = useScheduleBlockedLabel(i18n)
/** Only a popover with something in it opens: a published file post not yet saved as a record has no live version, save time or difference. */
const opens = computed(() => props.interactive && (!!props.status.live || props.status.draftSavedAt !== null || props.status.draftDiffers))
</script>

<template>
  <template v-if="status.state === 'published'">
    <AnchoredPanel v-if="opens" :label="t('postStatus.label')" bare align="start">
      <template #trigger>
        <PostStatusSegments :changes="status.draftDiffers" chevron />
      </template>
      <template #default="{ close }">
        <div class="status-popover">
          <dl>
            <div v-if="status.live"><dt>{{ t('postStatus.live') }}</dt><dd>{{ status.live.publishedBy
              ? t('postStatus.publishedBy', { when: formatDateTime(status.live.publishedAt, dateLocale), name: status.live.publishedBy.name })
              : t('postStatus.publishedAt', { when: formatDateTime(status.live.publishedAt, dateLocale) }) }}</dd></div>
            <div v-if="status.draftSavedAt !== null"><dt>{{ t('postStatus.draftLine') }}</dt><dd>{{ t('postStatus.savedAt', { when: formatRelative(status.draftSavedAt, Date.now(), dateLocale) }) }}</dd></div>
          </dl>
          <div v-if="status.draftDiffers" class="status-actions">
            <button type="button" :disabled="busy" @click="close(); emit('view')">{{ t('postStatus.view') }}</button>
            <button type="button" :disabled="busy" @click="close(); emit('discard')">{{ t('postStatus.discard') }}</button>
            <button type="button" class="primary" :disabled="busy" @click="close(); emit('publish')">{{ t('postStatus.publish') }}</button>
          </div>
        </div>
      </template>
    </AnchoredPanel>
    <PostStatusSegments v-else-if="interactive" :changes="status.draftDiffers" />
    <template v-else>
      <Badge variant="published" dot>{{ t('postStatus.published') }}</Badge>
      <Badge v-if="status.draftDiffers" variant="draft" dot>{{ t('postStatus.changes') }}</Badge>
    </template>
  </template>
  <Badge v-else-if="status.state === 'invalidPublishAt'" variant="warning" dot :title="t('postStatus.storedValue', { value: status.invalidPublishAt ?? '' })">{{ t('postStatus.invalidPublishAt') }}</Badge>
  <Badge v-else-if="status.state === 'scheduleBlocked'" variant="warning" dot>{{ scheduleBlockedLabel(status.scheduledFor) }}</Badge>
  <Badge v-else-if="status.state === 'scheduled' && status.scheduledFor" variant="scheduled" dot>{{ t('postStatus.scheduled', { when: formatDateTime(status.scheduledFor, dateLocale) }) }}</Badge>
  <!-- A state this page does not know shows no pill rather than a wrong one. -->
  <Badge v-else-if="status.state === 'draft' || status.state === 'scheduled'" variant="draft" dot>{{ t('postStatus.draft') }}</Badge>
</template>

<style scoped>
.status-popover { box-sizing: border-box; width: min(400px, calc(100vw - 30px)); padding: 8px 10px; font: 13px/1.5 ui-sans-serif, system-ui, sans-serif; white-space: normal; }
.status-popover dl { display: grid; gap: 6px; margin: 0; }
.status-popover dl > div { display: grid; grid-template-columns: 44px 1fr; gap: 8px; }
.status-popover dt { color: var(--admin-muted); }
.status-popover dd { margin: 0; }
.status-actions { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 14px; padding-top: 12px; border-top: 1px solid var(--admin-border); }
.status-actions button { display: inline-flex; align-items: center; justify-content: center; min-height: 32px; padding: 4px 11px; border: 1px solid var(--admin-control-border); border-radius: 4px; background: var(--admin-bg); color: var(--admin-fg); font: inherit; font-size: 12px; cursor: pointer; }
.status-actions button:disabled { opacity: .55; cursor: default; }
.status-actions .primary { margin-left: auto; border-color: var(--admin-accent); background: var(--admin-accent); color: var(--admin-accent-fg); }
@media (max-width: 700px) { .status-actions button { min-height: 44px; } }
</style>
