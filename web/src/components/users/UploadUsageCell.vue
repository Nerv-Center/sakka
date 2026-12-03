<script setup lang="ts">
/**
 * One account's upload usage: the used size, then the allowance with a
 * bar when one applies. Admins are exempt from allowances, so their
 * cell shows the size and `Admin` whatever allowance is stored.
 */
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { UploadAllowance } from '@/api/types'
import { formatSize, formatSizeDown } from '@/components/media/media-file'
import UploadUsageMeter from '@/components/media/UploadUsageMeter.vue'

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
</script>

<template>
  <div class="min-w-[130px] text-[13px]">
    <div v-if="limit">{{ t('pages.usersPage.uploads.usedOf', { used: formatSizeDown(usedBytes), allowance: formatSize(limit) }) }}</div>
    <div v-else>{{ used }}</div>
    <div v-if="note" class="text-xs text-admin-muted">{{ note }}</div>
    <UploadUsageMeter
      v-if="limit"
      :used="usedBytes"
      :limit="limit"
      :label="t('pages.usersPage.uploads.column')"
      class="mt-1 w-[110px] h-1"
    />
  </div>
</template>
