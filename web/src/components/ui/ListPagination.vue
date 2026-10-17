<script setup lang="ts">
import { computed } from 'vue'
import { useNavigationI18n } from '@/composables/useNavigationI18n'

const props = defineProps<{ page: number; total: number; pageSize: number; label?: string }>()
const emit = defineEmits<{ 'update:page': [page: number] }>()
const { t } = useNavigationI18n()
const last = computed(() => Math.max(1, Math.ceil(props.total / props.pageSize)))
</script>

<template>
  <div class="list-pagination">
    <span role="status">{{ t('range', { start: total ? (page - 1) * pageSize + 1 : 0, end: Math.min(page * pageSize, total), total }) }}{{ label ? ` ${label}` : '' }}</span>
    <div class="list-pagination-controls">
      <button type="button" class="btn-secondary" :aria-label="t('previousPage')" :disabled="page <= 1" @click="emit('update:page', page - 1)"><span class="i-carbon-chevron-left" aria-hidden="true" /></button>
      <span>{{ t('pageOf', { page, total: last }) }}</span>
      <button type="button" class="btn-secondary" :aria-label="t('nextPage')" :disabled="page >= last" @click="emit('update:page', page + 1)"><span class="i-carbon-chevron-right" aria-hidden="true" /></button>
    </div>
  </div>
</template>

<style scoped>
.list-pagination { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px 12px; flex-shrink: 0; color: var(--admin-muted); font-size: 12px; }
.list-pagination-controls { display: flex; align-items: center; gap: 8px; margin-left: auto; }
.list-pagination-controls button { display: grid; place-items: center; width: 36px; height: 36px; padding: 0; }
@media(max-width:600px) { .list-pagination { font-size: 11px; } .list-pagination-controls button { width: 44px; height: 44px; } }
</style>
