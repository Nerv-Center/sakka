<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { CategoryDeletion } from '@/api/generated'

const props = defineProps<{ deletion: CategoryDeletion, busy: boolean }>()
defineEmits<{ stop: [], resume: [], keep: [] }>()

const { t, locale } = useI18n()

const stopped = computed(() => props.deletion.state === 'stopped')
const finishing = computed(() => props.deletion.phase === 'records')
/** A batch is due: the delete runs and is not waiting for a post being published. */
const busyWithBatch = computed(() => !stopped.value && props.deletion.waiting_since == null)

const moved = computed(() => props.deletion.moved_to_general + props.deletion.moved_to_target)
const total = computed(() => moved.value + props.deletion.remaining)
const width = computed(() => {
  if (finishing.value) return '100%'
  return total.value ? `${Math.round((moved.value / total.value) * 1000) / 10}%` : '0%'
})

const message = computed(() => {
  const format = new Intl.NumberFormat(locale.value)
  const counts = { moved: format.format(moved.value), total: format.format(total.value) }
  if (stopped.value) return t('categoryDeletion.stopped', counts, total.value)
  if (props.deletion.waiting_since != null) return t('categoryDeletion.waiting')
  if (finishing.value) return t('categoryDeletion.finishing')
  return t('categoryDeletion.running', counts, total.value)
})

const reason = computed(() => t(`categoryDeletion.reasons.${props.deletion.stop_reason}`, {
  name: props.deletion.stop_detail ?? props.deletion.acting_name,
  slug: props.deletion.stop_detail ?? '',
}))

const button = 'px-2.5 py-1 text-xs rounded-md whitespace-nowrap cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed'
const secondary = `${button} border border-admin-border bg-transparent text-admin-fg`
const primary = `${button} border border-admin-accent bg-admin-accent text-admin-accent-fg`
</script>

<template>
  <div class="w-full mt-1.5 text-xs">
    <div
      class="h-1 rounded-sm overflow-hidden bg-admin-border"
      role="progressbar"
      aria-valuemin="0"
      :aria-valuemax="total"
      :aria-valuenow="moved"
      :aria-valuetext="message"
    >
      <div
        data-testid="deletion-bar"
        class="h-full"
        :class="stopped ? 'bg-admin-warning-text' : 'bg-admin-accent'"
        :style="{ width }"
      ></div>
    </div>
    <div class="flex items-center gap-2.5 mt-1.5">
      <div v-if="busyWithBatch" class="i-carbon-renew animate-spin shrink-0 text-admin-accent" aria-hidden="true"></div>
      <span class="text-admin-fg">{{ message }}</span>
      <template v-if="!stopped">
        <div class="flex-1"></div>
        <button type="button" :class="secondary" :disabled="busy" @click="$emit('stop')">{{ t('categoryDeletion.stop') }}</button>
      </template>
    </div>
    <template v-if="stopped">
      <div class="mt-1.5 text-admin-warning-text">{{ reason }}</div>
      <div class="flex justify-end gap-2.5 mt-1.5">
        <button type="button" :class="secondary" :disabled="busy" @click="$emit('keep')">{{ t('categoryDeletion.keep') }}</button>
        <button type="button" :class="primary" :disabled="busy" @click="$emit('resume')">{{ t('categoryDeletion.resume') }}</button>
      </div>
    </template>
  </div>
</template>
