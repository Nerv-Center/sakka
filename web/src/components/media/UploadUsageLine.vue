<script setup lang="ts">
/**
 * The viewer's upload usage at the top of the media library's upload panel:
 * their total against their allowance, or for an admin the site total
 * against the site cap. Renders nothing when neither limit applies or the
 * usage cannot be loaded. The page calls `reload()` after each upload.
 */
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { getUploadUsage } from '@/api/media'
import type { UploadUsage } from '@/api/types'
import { formatSize } from '@/components/media/media-file'

/** Share of the limit from which the bar shows the warning colour. */
const WARN_RATIO = 0.95

const { t } = useI18n()

const usage = ref<UploadUsage | null>(null)

async function reload() {
  try {
    usage.value = await getUploadUsage()
  } catch {
    usage.value = null
  }
}

onMounted(reload)
defineExpose({ reload })

/** The figure to show: the account's allowance first, else the site cap. */
const line = computed<{ used: number, limit: number, key: string } | null>(() => {
  const u = usage.value
  if (!u) return null
  if (u.allowance_bytes) {
    return { used: u.used_bytes, limit: u.allowance_bytes, key: 'media.uploadUsage.yours' }
  }
  if (u.site_cap_bytes && u.site_used_bytes != null) {
    return { used: u.site_used_bytes, limit: u.site_cap_bytes, key: 'media.uploadUsage.site' }
  }
  return null
})

const text = computed(() =>
  line.value ? t(line.value.key, { used: formatSize(line.value.used), limit: formatSize(line.value.limit) }) : '',
)
const percent = computed(() => (line.value ? Math.min(100, Math.round((line.value.used / line.value.limit) * 100)) : 0))
const warn = computed(() => line.value !== null && line.value.used >= line.value.limit * WARN_RATIO)
</script>

<template>
  <div v-if="line" class="mb-3.5 max-w-[360px]">
    <div class="text-[13px] text-admin-fg mb-1">{{ text }}</div>
    <div
      role="progressbar"
      :aria-label="text"
      :aria-valuenow="percent"
      aria-valuemin="0"
      aria-valuemax="100"
      class="h-1.5 rounded-full bg-admin-border overflow-hidden"
    >
      <div class="h-full rounded-full" :class="warn ? 'bg-admin-warning' : 'bg-admin-accent'" :style="{ width: `${percent}%` }" />
    </div>
  </div>
</template>
