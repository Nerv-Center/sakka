<script setup lang="ts">
/**
 * The viewer's upload usage, in the media library's upload panel and in MediaBrowser's row (with `flush`):
 * their total against their allowance, or for an admin the site total
 * against the site cap. Renders nothing when neither limit applies or the
 * first load fails. The page calls `reload()` after each upload; a failed
 * reload keeps the last figure, and a reload that finishes after a newer
 * one is ignored. `shown` reports when the line appears or goes.
 */
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { getUploadUsage } from '@/api/media'
import type { UploadUsage } from '@/api/types'
import { formatSize, formatSizeDown } from '@/components/media/media-file'
import UploadUsageMeter from '@/components/media/UploadUsageMeter.vue'
import { usageFigure } from '@/components/media/upload-usage'

const props = defineProps<{
  /** Drops the bottom margin the media page uses, for a row that sets its own spacing. */
  flush?: boolean
}>()
const emit = defineEmits<{ shown: [shown: boolean] }>()

const { t } = useI18n()

const usage = ref<UploadUsage | null>(null)
let latest = 0

async function reload() {
  const seq = ++latest
  try {
    const next = await getUploadUsage()
    if (seq === latest) usage.value = next
  } catch {
    // Keep the last figure; without one the line stays hidden.
  }
}

onMounted(reload)
defineExpose({ reload })

const line = computed(() => (usage.value ? usageFigure(usage.value) : null))
watch(() => line.value !== null, shown => emit('shown', shown))

const text = computed(() =>
  line.value
    ? t(line.value.scope === 'account' ? 'media.uploadUsage.yours' : 'media.uploadUsage.site', { used: formatSizeDown(line.value.used), limit: formatSize(line.value.limit) })
    : '',
)
</script>

<template>
  <div v-if="line" class="max-w-[360px]" :class="{ 'mb-3.5': !props.flush }">
    <div class="text-[13px] text-admin-fg mb-1">{{ text }}</div>
    <UploadUsageMeter :used="line.used" :limit="line.limit" :label="text" class="h-1.5" />
  </div>
</template>
