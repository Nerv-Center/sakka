<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  createTag, deleteTag, getTagImpact, searchTags,
  type ListKind, type ListOwnerSpace, type ListTag,
} from '@/api/tag-lists'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import DataTable from '@/components/ui/DataTable.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import FilterBar from '@/components/ui/FilterBar.vue'
import IconButton from '@/components/ui/IconButton.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import OptionSelect from '@/components/ui/OptionSelect.vue'
import { toErrorMessage } from '@/utils/error'
import { failureText } from './failure'
import EditTagDialog from './EditTagDialog.vue'
import KindChip from './KindChip.vue'
import NameDialog from './NameDialog.vue'
import MergeTagDialog from './MergeTagDialog.vue'
import { tagDeleteMessage } from './impact-text'

/** The tags of one list: search, filter by kind, edit, merge, delete and add. A built-in list's tags can only be edited. */
const props = defineProps<{
  space: ListOwnerSpace
  list: number
  kinds: ListKind[]
  canDeleteOrMerge: boolean
  builtin: boolean
}>()
const emit = defineEmits<{ changed: [] }>()
const { t } = useI18n()

const PAGE_SIZE = 50
const SEARCH_DELAY_MS = 250

const tags = ref<ListTag[]>([])
const total = ref(0)
const page = ref(0)
const query = ref('')
const kindFilter = ref('')
const loading = ref(true)
const error = ref('')

let loadSeq = 0
async function load() {
  const seq = ++loadSeq
  try {
    const result = await searchTags(props.space, props.list, {
      q: query.value.trim(),
      kind: kindFilter.value ? Number(kindFilter.value) : null,
      limit: PAGE_SIZE,
      offset: page.value * PAGE_SIZE,
    })
    if (seq !== loadSeq) return
    if (result.tags.length === 0 && page.value > 0 && result.total > 0) {
      // The last tag of the last page was removed: show the page before it.
      page.value = Math.ceil(result.total / PAGE_SIZE) - 1
      await load()
      return
    }
    tags.value = result.tags
    total.value = result.total
    error.value = ''
  } catch (e) {
    if (seq === loadSeq) error.value = toErrorMessage(e, t('tagLists.tags.loadFailed'))
  } finally {
    if (seq === loadSeq) loading.value = false
  }
}
onMounted(load)

let searchTimer: ReturnType<typeof setTimeout> | undefined
watch(query, () => {
  clearTimeout(searchTimer)
  searchTimer = setTimeout(() => { page.value = 0; load() }, SEARCH_DELAY_MS)
})
watch(kindFilter, () => { page.value = 0; load() })
onBeforeUnmount(() => clearTimeout(searchTimer))

async function reload() {
  await load()
  emit('changed')
}

const kindById = computed(() => new Map(props.kinds.map(kind => [kind.id, kind])))
const kindOptions = computed(() => props.kinds.map(kind => ({ value: String(kind.id), label: kind.name })))
const totalPages = computed(() => Math.max(1, Math.ceil(total.value / PAGE_SIZE)))
const filtered = computed(() => query.value.trim() !== '' || kindFilter.value !== '')

const columns = computed(() => [
  { key: 'name', label: t('tagLists.tags.tag'), sortable: false },
  { key: 'kind', label: t('tagLists.tags.kind'), sortable: false },
  { key: 'aliases', label: t('tagLists.tags.aliases'), sortable: false },
  { key: 'implies', label: t('tagLists.tags.implies'), sortable: false },
  { key: 'media_items', label: t('tagLists.tags.mediaItems'), sortable: false },
  { key: '_actions', label: '', sortable: false },
])

// --- Editing, merging, deleting
const editing = ref<ListTag | null>(null)
const merging = ref<ListTag | null>(null)
const deleting = ref<{ tag: ListTag; details: string[] } | null>(null)
const deleteBusy = ref(false)

async function askDelete(tag: ListTag) {
  editing.value = null
  error.value = ''
  try {
    deleting.value = { tag, details: tagDeleteMessage(t, await getTagImpact(props.space, props.list, tag.id)) }
  } catch (e) {
    error.value = failureText(t, 'tagLists.tags.deleteFailed', e)
  }
}

async function confirmDelete() {
  if (!deleting.value) return
  deleteBusy.value = true
  try {
    await deleteTag(props.space, props.list, deleting.value.tag.id)
    deleting.value = null
    await reload()
  } catch (e) {
    deleting.value = null
    error.value = failureText(t, 'tagLists.tags.deleteFailed', e)
  } finally {
    deleteBusy.value = false
  }
}

// --- New tag
const creating = ref(false)
const newKind = ref('')
function openCreate() {
  newKind.value = String(props.kinds[0]?.id ?? '')
  creating.value = true
}
async function create(name: string) {
  await createTag(props.space, props.list, { name, kind: Number(newKind.value) })
}
async function created() {
  creating.value = false
  await reload()
}
</script>

<template>
  <div>
    <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />
    <FilterBar v-model:search="query" :placeholder="t('tagLists.tags.searchPlaceholder')" expandable="never" search-class="w-56 max-w-full" class="mb-3">
      <template #filters>
        <OptionSelect v-model="kindFilter" :options="kindOptions" :placeholder="t('tagLists.tags.allKinds')" :aria-label="t('tagLists.tags.kindFilter')" />
      </template>
      <template v-if="!builtin" #actions>
        <button type="button" class="btn-primary flex items-center gap-1.5" :disabled="!kinds.length" @click="openCreate">
          <span class="i-carbon-add text-sm" aria-hidden="true" />{{ t('tagLists.tags.newTag') }}
        </button>
      </template>
    </FilterBar>

    <LoadingPlaceholder v-if="loading" :text="t('tagLists.loading')" />
    <DataTable
      v-else
      :rows="tags" :columns="columns" :key-fn="tag => String(tag.id)"
      :page="page" :total-pages="totalPages" :total-count="total"
      :has-prev="page > 0" :has-next="page + 1 < totalPages"
      @prev-page="page--; load()" @next-page="page++; load()"
    >
      <template #row="{ row }">
        <td class="px-4 py-2.5 font-medium text-admin-fg">{{ row.name }}</td>
        <td class="px-4 py-2.5"><KindChip v-if="kindById.get(row.kind)" :name="kindById.get(row.kind)!.name" :hue="kindById.get(row.kind)!.hue" /></td>
        <td class="px-4 py-2.5 text-sm text-admin-muted">{{ row.aliases.join(', ') }}</td>
        <td class="px-4 py-2.5 text-sm text-admin-muted">{{ row.implies.map(i => i.name).join(', ') }}</td>
        <td class="px-4 py-2.5 text-sm text-right">{{ row.media_items }}</td>
        <td class="px-4 py-2.5">
          <div class="flex items-center justify-end gap-1">
            <IconButton icon="i-carbon-edit" :label="t('tagLists.tags.edit', { name: row.name })" @click="editing = row" />
            <template v-if="!builtin">
              <span :title="canDeleteOrMerge ? undefined : t('tagLists.editor.adminOnly')">
                <IconButton icon="i-carbon-merge" :label="t('tagLists.tags.merge', { name: row.name })" :disabled="!canDeleteOrMerge" @click="merging = row" />
              </span>
              <span :title="canDeleteOrMerge ? undefined : t('tagLists.editor.adminOnly')">
                <IconButton icon="i-carbon-trash-can" variant="danger" :label="t('tagLists.tags.delete', { name: row.name })" :disabled="!canDeleteOrMerge" @click="askDelete(row)" />
              </span>
            </template>
          </div>
        </td>
      </template>
      <template #card="{ row }">
        <div class="flex items-center gap-2">
          <span class="font-medium text-sm text-admin-fg min-w-0 truncate">{{ row.name }}</span>
          <KindChip v-if="kindById.get(row.kind)" :name="kindById.get(row.kind)!.name" :hue="kindById.get(row.kind)!.hue" />
          <div class="flex-1" />
          <IconButton icon="i-carbon-edit" :label="t('tagLists.tags.edit', { name: row.name })" @click="editing = row" />
        </div>
        <div class="text-xs text-admin-muted mt-1">{{ t('tagLists.mediaItemCount', row.media_items) }}</div>
        <div v-if="row.aliases.length" class="text-xs text-admin-muted">{{ t('tagLists.tags.aliasesLine', { list: row.aliases.join(', ') }) }}</div>
        <div v-if="row.implies.length" class="text-xs text-admin-muted">{{ t('tagLists.tags.impliesLine', { list: row.implies.map(i => i.name).join(', ') }) }}</div>
        <div v-if="!builtin" class="flex items-center gap-1 mt-2">
          <span :title="canDeleteOrMerge ? undefined : t('tagLists.editor.adminOnly')">
            <IconButton icon="i-carbon-merge" :label="t('tagLists.tags.merge', { name: row.name })" :disabled="!canDeleteOrMerge" @click="merging = row" />
          </span>
          <span :title="canDeleteOrMerge ? undefined : t('tagLists.editor.adminOnly')">
            <IconButton icon="i-carbon-trash-can" variant="danger" :label="t('tagLists.tags.delete', { name: row.name })" :disabled="!canDeleteOrMerge" @click="askDelete(row)" />
          </span>
        </div>
      </template>
      <template #empty>
        <div class="text-sm text-admin-muted">{{ filtered ? t('tagLists.tags.noMatch') : t('tagLists.tags.empty') }}</div>
      </template>
    </DataTable>

    <EditTagDialog
      v-if="editing" :key="editing.id" :space="space" :list="list" :tag="editing" :kind="kindById.get(editing.kind)" :kinds="kinds"
      :builtin="builtin" :can-delete-or-merge="canDeleteOrMerge"
      @saved="reload" @close="editing = null" @delete="askDelete(editing)"
    />
    <MergeTagDialog v-if="merging" :space="space" :list="list" :tag="merging" :kinds="kinds" @merged="merging = null; reload()" @close="merging = null" />
    <ConfirmModal
      v-if="deleting" variant="danger" :title="t('tagLists.tags.deleteTitle', { name: deleting.tag.name })" :details="deleting.details"
      :confirm-label="t('tagLists.tags.deleteAction')" :loading="deleteBusy" @confirm="confirmDelete" @cancel="deleting = null"
    />
    <NameDialog v-if="creating" :title="t('tagLists.tags.createTitle')" :confirm-label="t('tagLists.tags.createAction')" :run="create" @done="created" @close="creating = false">
      <template #default="{ saving }">
        <div>
          <div class="block text-xs text-admin-muted mb-1">{{ t('tagLists.tags.kind') }}</div>
          <OptionSelect v-model="newKind" :options="kindOptions" :clearable="false" :disabled="saving" size="lg" :aria-label="t('tagLists.tags.kind')" />
        </div>
      </template>
    </NameDialog>
  </div>
</template>
