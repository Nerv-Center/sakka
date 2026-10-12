<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import type { BaitaiJobView } from '@/api/types'
defineProps<{ job: BaitaiJobView; elapsed?: string }>()
const { t } = useI18n()
</script>
<template>
  <div v-if="job.status === 'processing'" class="min-w-24 text-xs text-admin-muted">
    <div class="flex justify-between gap-3 mb-1.5 tabular-nums"><span>{{ job.progress }}%</span><span v-if="elapsed">{{ elapsed }} {{ t('pages.baitaiPage.ux.elapsed') }}</span></div>
    <div role="progressbar" :aria-label="t('pages.baitaiPage.colProgress')" :aria-valuenow="job.progress" :aria-valuemin="0" :aria-valuemax="100" class="h-1.5 rounded-full bg-admin-border overflow-hidden">
      <div class="h-full bg-admin-accent transition-all duration-700 motion-reduce:transition-none" :style="{ width: `${job.progress}%` }" />
    </div>
  </div>
  <span v-else class="text-xs text-admin-muted">{{ job.status === 'done' ? '100%' : job.status === 'pending' ? t('pages.baitaiPage.ux.queued') : '—' }}</span>
</template>
