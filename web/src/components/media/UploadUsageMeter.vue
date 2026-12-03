<script setup lang="ts">
/**
 * A bar for an upload total against its limit, shared by the media
 * library's usage line and the Users page's usage cell. The bar and
 * `aria-valuenow` stop at 100 percent; from 95 percent the bar shows the
 * warning colour. The caller sets the size with classes on the root.
 */
import { computed } from 'vue'

/** Share of the limit from which the bar shows the warning colour. */
const WARN_RATIO = 0.95

const props = defineProps<{
  used: number
  /** A limit above 0. */
  limit: number
  label: string
}>()

const percent = computed(() => Math.min(100, Math.round((props.used / props.limit) * 100)))
const warn = computed(() => props.used >= props.limit * WARN_RATIO)
</script>

<template>
  <div
    role="progressbar"
    :aria-label="label"
    :aria-valuenow="percent"
    aria-valuemin="0"
    aria-valuemax="100"
    class="rounded-full bg-admin-border overflow-hidden"
  >
    <div class="h-full rounded-full" :class="warn ? 'bg-admin-warning' : 'bg-admin-accent'" :style="{ width: `${percent}%` }" />
  </div>
</template>
