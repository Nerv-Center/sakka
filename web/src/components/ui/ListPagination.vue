<script setup lang="ts">
import { computed } from 'vue'
import { useNavigationI18n } from '@/composables/useNavigationI18n'

const props = defineProps<{ page: number; total: number; pageSize: number; label?: string; busy?: boolean; busyLabel?: string }>()
const emit = defineEmits<{ 'update:page': [page: number] }>()
const { t, locale } = useNavigationI18n()
const last = computed(() => Math.max(1, Math.ceil(props.total / props.pageSize)))
const formatter = computed(() => new Intl.NumberFormat(locale.value))
const range = computed(() => t('range', {
  start: formatter.value.format(props.total ? (props.page - 1) * props.pageSize + 1 : 0),
  end: formatter.value.format(Math.min(props.page * props.pageSize, props.total)),
  total: formatter.value.format(props.total),
}))
const pageOf = computed(() => t('pageOf', {
  page: formatter.value.format(props.page),
  total: formatter.value.format(last.value),
}))
</script>

<template>
  <div class="list-pagination">
    <span role="status">{{ range }}{{ label ? ` ${label}` : '' }}</span>
    <div class="list-pagination-controls">
      <button type="button" class="btn-secondary" :aria-label="t('previousPage')" :disabled="busy || page <= 1" @click="emit('update:page', page - 1)"><span class="i-carbon-chevron-left" aria-hidden="true" /></button>
      <span :role="busy || busyLabel ? 'status' : undefined" class="inline-flex items-center gap-1.5">
        <template v-if="busy">
          <span class="i-carbon-renew animate-spin" aria-hidden="true" />
          {{ busyLabel }}
        </template>
        <template v-else>{{ pageOf }}</template>
      </span>
      <button type="button" class="btn-secondary" :aria-label="t('nextPage')" :disabled="busy || page >= last" @click="emit('update:page', page + 1)"><span class="i-carbon-chevron-right" aria-hidden="true" /></button>
    </div>
  </div>
</template>

<style scoped>
.list-pagination { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px 12px; flex-shrink: 0; color: var(--admin-muted); font-size: 12px; }
.list-pagination-controls { display: flex; align-items: center; gap: 8px; margin-left: auto; }
.list-pagination-controls button { display: grid; place-items: center; width: 36px; height: 36px; padding: 0; }
@media(max-width:600px) { .list-pagination { font-size: 11px; } .list-pagination-controls button { width: 44px; height: 44px; } }
</style>
