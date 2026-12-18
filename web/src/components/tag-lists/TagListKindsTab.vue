<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import type { ListKind, ListOwnerSpace } from '@/api/tag-lists'
import DataTable from '@/components/ui/DataTable.vue'
import IconButton from '@/components/ui/IconButton.vue'
import EditKindDialog from './EditKindDialog.vue'
import KindChip from './KindChip.vue'

/** The kinds of one list, each in its colour. A built-in list's kinds cannot be added or edited. */
defineProps<{ space: ListOwnerSpace; list: number; kinds: ListKind[]; builtin: boolean }>()
const emit = defineEmits<{ changed: [] }>()
const { t } = useI18n()

const columns = computed(() => [
  { key: 'name', label: t('tagLists.kinds.kind'), sortable: false },
  { key: 'cardinality', label: t('tagLists.kinds.perItem'), sortable: false },
  { key: 'tags', label: t('tagLists.kinds.tags'), sortable: false },
  { key: '_actions', label: '', sortable: false },
])

const editing = ref<ListKind | null>(null)
const creating = ref(false)
const perItem = (kind: ListKind) => kind.cardinality === 'one' ? t('tagLists.kinds.one') : t('tagLists.kinds.anyNumber')

function saved() {
  editing.value = null
  creating.value = false
  emit('changed')
}
</script>

<template>
  <div>
    <div v-if="!builtin" class="flex justify-end mb-3">
      <button type="button" class="btn-primary flex items-center gap-1.5" @click="creating = true">
        <span class="i-carbon-add text-sm" aria-hidden="true" />{{ t('tagLists.kinds.new') }}
      </button>
    </div>
    <DataTable :rows="kinds" :columns="columns" :key-fn="kind => String(kind.id)">
      <template #row="{ row }">
        <td class="px-4 py-2.5"><KindChip :name="row.name" :hue="row.hue" /></td>
        <td class="px-4 py-2.5 text-sm">{{ perItem(row) }}</td>
        <td class="px-4 py-2.5 text-sm text-right">{{ row.tags }}</td>
        <td class="px-4 py-2.5">
          <div v-if="!builtin" class="flex items-center justify-end">
            <IconButton icon="i-carbon-edit" :label="t('tagLists.kinds.edit', { name: row.name })" @click="editing = row" />
          </div>
        </td>
      </template>
      <template #card="{ row }">
        <div class="flex items-center gap-2">
          <KindChip :name="row.name" :hue="row.hue" />
          <div class="flex-1" />
          <IconButton v-if="!builtin" icon="i-carbon-edit" :label="t('tagLists.kinds.edit', { name: row.name })" @click="editing = row" />
        </div>
        <div class="text-xs text-admin-muted mt-1">{{ perItem(row) }}, {{ t('tagLists.tagCount', row.tags) }}</div>
      </template>
    </DataTable>
    <EditKindDialog v-if="editing" :key="editing.id" :space="space" :list="list" :kind="editing" @saved="saved" @close="editing = null" />
    <EditKindDialog v-if="creating" :space="space" :list="list" :kind="null" @saved="saved" @close="creating = false" />
  </div>
</template>
