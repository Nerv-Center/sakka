<script setup lang="ts">
/**
 * One account's upload usage: the used size, then the allowance with a
 * bar when one applies. Admins are exempt from allowances, so their
 * cell shows the size and `Admin` whatever allowance is stored.
 */
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { UploadAllowance } from '@/api/types'
import { formatSize } from '@/components/media/media-file'

/** Share of the allowance from which the bar shows the warning colour. */
const WARN_RATIO = 0.95

const props = defineProps<{
  usedBytes: number
  allowance: UploadAllowance
  role: string
  /** The site default allowance; null or 0 means no default. */
  defaultAllowanceBytes: number | null
}>()

const { t } = useI18n()

/** The allowance that applies to this account in bytes, or null. */
const limit = computed<number | null>(() => {
  if (props.role === 'admin') return null
  const a = props.allowance
  if (a.kind === 'bytes') return a.bytes && a.bytes > 0 ? a.bytes : null
  if (a.kind === 'default') return props.defaultAllowanceBytes && props.defaultAllowanceBytes > 0 ? props.defaultAllowanceBytes : null
  return null
})

const note = computed(() => {
  if (props.role === 'admin') return t('pages.usersPage.uploads.admin')
  if (props.allowance.kind === 'none') return t('pages.usersPage.uploads.noLimit')
  return ''
})

const used = computed(() => formatSize(props.usedBytes))
const percent = computed(() => (limit.value ? Math.min(100, Math.round((props.usedBytes / limit.value) * 100)) : 0))
const warn = computed(() => limit.value !== null && props.usedBytes >= limit.value * WARN_RATIO)
</script>

<template>
  <div class="min-w-[130px] text-[13px]">
    <div v-if="limit">{{ t('pages.usersPage.uploads.usedOf', { used, allowance: formatSize(limit) }) }}</div>
    <div v-else>{{ used }}</div>
    <div v-if="note" class="text-xs text-admin-muted">{{ note }}</div>
    <div
      v-if="limit"
      role="progressbar"
      :aria-label="t('pages.usersPage.uploads.column')"
      :aria-valuenow="percent"
      aria-valuemin="0"
      aria-valuemax="100"
      class="mt-1 w-[110px] h-1 rounded-full bg-admin-border overflow-hidden"
    >
      <div class="h-full rounded-full" :class="warn ? 'bg-admin-warning' : 'bg-admin-accent'" :style="{ width: `${percent}%` }" />
    </div>
  </div>
</template>
