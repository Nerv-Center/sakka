<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { createInstanceTagList, listInstanceTagLists, type InstanceListRow } from '@/api/tag-lists'
import NameDialog from '@/components/tag-lists/NameDialog.vue'
import TagListEditor from '@/components/tag-lists/TagListEditor.vue'
import { listIconClass } from '@/components/tag-lists/list-icons'
import Badge from '@/components/ui/Badge.vue'
import DataTable from '@/components/ui/DataTable.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import IconButton from '@/components/ui/IconButton.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import { toErrorMessage } from '@/utils/error'

/** Instance settings, Tag lists: the instance's lists, and the editor of the one the address names. */
const { t } = useI18n()
const route = useRoute()
const router = useRouter()

const BASE = '/admin/settings/tag-lists'
const listParam = computed(() => route.params.list as string | undefined)

const lists = ref<InstanceListRow[]>([])
const loading = ref(true)
const error = ref('')

async function load() {
  try {
    lists.value = (await listInstanceTagLists()).lists
    error.value = ''
  } catch (e) {
    error.value = toErrorMessage(e, t('tagLists.loadFailed'))
  } finally {
    loading.value = false
  }
}
// The lists page loads its data; the editor of one list loads its own.
watch(listParam, param => { if (!param) load() }, { immediate: true })

const columns = computed(() => [
  { key: 'name', label: t('tagLists.lists.name'), sortable: false },
  { key: 'tags', label: t('tagLists.lists.tags'), sortable: false },
  { key: 'used', label: t('tagLists.lists.usedIn'), sortable: false },
  { key: 'offered', label: t('tagLists.lists.offeredTo'), sortable: false },
  { key: '_actions', label: '', sortable: false },
])

const usedIn = (row: InstanceListRow) => row.builtin ? t('tagLists.allSpaces') : t('tagLists.spaceCount', row.spaces_using)
function offeredTo(row: InstanceListRow): string {
  if (row.builtin || row.offered_to_all) return t('tagLists.allSpaces')
  const names = row.offered_to.map(space => space.name)
  if (row.hidden_offers > 0) names.push(t('tagLists.otherSpaceCount', row.hidden_offers))
  return names.length ? names.join(', ') : t('tagLists.none')
}
const onlyRating = computed(() => lists.value.every(row => row.builtin != null))

const open = (id: number) => router.push(`${BASE}/${id}`)
const backToLists = () => router.push(BASE)

const creating = ref(false)
async function create(name: string) {
  return (await createInstanceTagList(name)).id
}
async function created(id: unknown) {
  creating.value = false
  await open(Number(id))
}
</script>

<template>
  <div class="min-w-0" data-testid="tag-lists-settings">
    <TagListEditor
      v-if="listParam" :key="listParam" :space="null" :list="Number(listParam)"
      :back-label="t('tagLists.nav.tagLists')" @back="backToLists" @deleted="backToLists"
    />
    <template v-else>
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />
      <div class="flex justify-end mb-3">
        <button type="button" class="btn-primary flex items-center gap-1.5" @click="creating = true">
          <span class="i-carbon-add text-sm" aria-hidden="true" />{{ t('tagLists.newList') }}
        </button>
      </div>
      <LoadingPlaceholder v-if="loading" :text="t('tagLists.loading')" />
      <template v-else>
        <DataTable :rows="lists" :columns="columns" :key-fn="row => String(row.id)">
          <template #row="{ row }">
            <td class="px-4 py-2.5">
              <span class="flex items-center gap-2 font-medium text-admin-fg">
                <span :class="listIconClass(row.icon)" class="text-admin-muted" aria-hidden="true" />{{ row.name }}
                <Badge v-if="row.builtin" variant="gray" size="xs">{{ t('tagLists.builtIn') }}</Badge>
              </span>
            </td>
            <td class="px-4 py-2.5 text-sm text-right">{{ row.tags }}</td>
            <td class="px-4 py-2.5 text-sm">{{ usedIn(row) }}</td>
            <td class="px-4 py-2.5 text-sm">{{ offeredTo(row) }}</td>
            <td class="px-4 py-2.5">
              <div class="flex justify-end">
                <IconButton icon="i-carbon-edit" :label="t('tagLists.editList', { name: row.name })" @click="open(row.id)" />
              </div>
            </td>
          </template>
          <template #card="{ row }">
            <div class="flex items-center gap-2">
              <span :class="listIconClass(row.icon)" class="text-admin-muted" aria-hidden="true" />
              <span class="font-medium text-sm text-admin-fg min-w-0 truncate">{{ row.name }}</span>
              <Badge v-if="row.builtin" variant="gray" size="xs">{{ t('tagLists.builtIn') }}</Badge>
              <div class="flex-1" />
              <IconButton icon="i-carbon-edit" :label="t('tagLists.editList', { name: row.name })" @click="open(row.id)" />
            </div>
            <div class="text-xs text-admin-muted mt-1">{{ t('tagLists.tagCount', row.tags) }}, {{ usedIn(row) }}</div>
            <div class="text-xs text-admin-muted">{{ t('tagLists.lists.offeredTo') }}: {{ offeredTo(row) }}</div>
          </template>
        </DataTable>
        <EmptyState v-if="onlyRating && !error" compact :action-label="t('tagLists.newList')" @action="creating = true">{{ t('tagLists.noLists') }}</EmptyState>
      </template>
    </template>

    <NameDialog
      v-if="creating" :title="t('tagLists.newList')" :confirm-label="t('tagLists.createList')"
      :run="create" @done="created" @close="creating = false"
    />
  </div>
</template>
