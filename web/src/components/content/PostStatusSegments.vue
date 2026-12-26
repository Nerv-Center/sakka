<script setup lang="ts">
import { usePostPageI18n } from '../../composables/usePostPageI18n'
import Badge from '../ui/Badge.vue'

/** Published, joined by "Changes not published" while `changes`; `chevron` when it opens a popover. */
defineProps<{ changes: boolean; chevron?: boolean }>()
const { t } = usePostPageI18n()
</script>

<template>
  <span class="status-pill">
    <Badge variant="published">{{ t('postStatus.published') }}</Badge> <Badge v-if="changes" class="changes" variant="warning">{{ t('postStatus.changes') }}</Badge>
    <span v-if="chevron" class="chevron i-carbon-chevron-down" aria-hidden="true"></span>
  </span>
</template>

<style scoped>
.status-pill { display: inline-flex; align-items: center; gap: 5px; padding: 3px 0; border-radius: 4px; font-family: ui-sans-serif, system-ui, sans-serif; letter-spacing: 0; text-transform: none; white-space: nowrap; }
.chevron { flex: none; width: 12px; height: 12px; color: var(--admin-muted); }
[aria-expanded='true'] .status-pill { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
</style>
