<script setup lang="ts">
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { listTrash, listSpaces, listCategories } from '@/api/client'
import { restoreTrashedPost, destroyTrashedPost, trashedPostKey } from '@/api/trash-actions'
import type { TrashedPost } from '@/api/types'
import PageHeader from '@/components/ui/PageHeader.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import DataTable from '@/components/ui/DataTable.vue'
import RowMenu from '@/components/ui/RowMenu.vue'
import DataTableToolbar from '@/components/ui/DataTableToolbar.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import OptionSelect from '@/components/ui/OptionSelect.vue'
import DateFilterSelect from '@/components/ui/DateFilterSelect.vue'
import { useDataTable, type ColumnDef } from '@/composables/useDataTable'
import { useTableFilters } from '@/composables/useTableFilters'
import { useDateFilter } from '@/composables/useDateFilter'
import { useLocationFilter } from '@/composables/useLocationFilter'
import { useUiDates } from '@/composables/useUiDates'
import { usePageLoad } from '@/composables/usePageLoad'
import { useConfirmAction } from '@/composables/useConfirmAction'
import { useNavigationI18n } from '@/composables/useNavigationI18n'
import { toErrorMessage } from '@/utils/error'

const { t } = useI18n()
const { t: navText } = useNavigationI18n()
const { date, dateTime } = useUiDates()

const items = ref<TrashedPost[]>([])
const actionError = ref('')

// Names for the location cell. A lookup that fails, or a space or category deleted since the post was
// trashed, is simply absent and the cell shows the slug.
const spaceNames = ref<Record<string, string>>({})
const categoryNames = ref<Record<string, string>>({})

const spaceLabel = (space: string) => spaceNames.value[space] ?? space
const categoryLabel = (space: string, category: string) => categoryNames.value[`${space}/${category}`] ?? category
const locationLabel = (p: TrashedPost) => `${spaceLabel(p.space)} / ${categoryLabel(p.space, p.category)}`
const locationPath = (p: TrashedPost) => `${p.space}/${p.category}`

async function loadLocationNames(posts: TrashedPost[]) {
  const spaces = [...new Set(posts.map(p => p.space))]
  const [spaceList, ...categoryLists] = await Promise.allSettled([listSpaces(), ...spaces.map(s => listCategories(s))])
  if (spaceList.status === 'fulfilled') {
    spaceNames.value = Object.fromEntries(spaceList.value.map(s => [s.slug, s.name]))
  }
  const names: Record<string, string> = {}
  categoryLists.forEach((result, i) => {
    if (result.status !== 'fulfilled') return
    for (const c of result.value) names[`${spaces[i]}/${c.slug}`] = c.name
  })
  categoryNames.value = names
}

const { loading, error: loadError } = usePageLoad(async () => {
  items.value = await listTrash()
  await loadLocationNames(items.value)
})

const headerCount = computed(() => t('pages.trashPage.headerCount', { n: items.value.length }))

const loc = useLocationFilter(items, p => p.space, p => p.category, { space: spaceLabel, category: categoryLabel })

const spaceFilterOptions = computed(() => [
  { value: '', label: navText('allSpaces') },
  ...loc.spaceOptions.value.map(s => ({ value: s.slug, label: s.name })),
])

const dateFilter = useDateFilter([
  { value: '7', label: t('pages.trashPage.date7Days'), days: 7 },
  { value: '30', label: t('pages.trashPage.date30Days'), days: 30 },
  { value: 'older', label: t('pages.trashPage.dateOlder'), days: 30, mode: 'before' },
])

const { filtered: filteredItems, activeCount: activeFilterCount } = useTableFilters<TrashedPost, [string, string[], string]>(
  items,
  [
    {
      key: 'space',
      value: loc.space,
      predicate: (p, v) => !v || p.space === v,
    },
    {
      key: 'categories',
      value: loc.categories,
      predicate: (p, v) => v.length === 0 || v.includes(p.category),
      isActive: () => loc.categories.value.length > 0,
    },
    {
      key: 'date',
      value: dateFilter.preset,
      predicate: p => dateFilter.matches(p.deleted_at),
      isActive: () => dateFilter.active.value,
    },
  ],
)

function itemKey(p: TrashedPost) {
  return trashedPostKey(p)
}

// ── DataTable ───────────────────────────────────────────────────────────────

const columns: ColumnDef[] = [
  { key: 'title', label: t('pages.trashPage.colTitle'), sortable: true },
  { key: 'space', label: t('pages.trashPage.colLocation'), sortable: true },
  { key: 'deleted_at', label: t('pages.trashPage.colDeleted'), sortable: true },
  { key: '_actions', label: '', sortable: false },
]

const table = useDataTable<TrashedPost>({
  rows: filteredItems,
  columns,
  keyFn: itemKey,
  searchFields: ['title', 'space', 'category', 'slug', 'tags'],
  defaultSort: { column: 'deleted_at', direction: 'desc' },
  pageSize: 25,
})

async function applyTrashAction(posts: TrashedPost[], action: (post: TrashedPost) => Promise<unknown>) {
  const completed = new Set<string>()
  try {
    for (const post of posts) {
      await action(post)
      completed.add(itemKey(post))
    }
    actionError.value = ''
  } finally {
    if (completed.size > 0) {
      items.value = items.value.filter(post => !completed.has(itemKey(post)))
      table.selected.value = new Set([...table.selected.value].filter(key => !completed.has(key)))
    }
  }
}

// ── Restore ─────────────────────────────────────────────────────────────────

const restoring = ref(false)

async function restorePosts(posts: TrashedPost[]) {
  restoring.value = true
  try {
    await applyTrashAction(posts, restoreTrashedPost)
  } catch (e: unknown) {
    actionError.value = toErrorMessage(e, 'Restore failed')
  } finally {
    restoring.value = false
  }
}

function restoreOne(post: TrashedPost) {
  return restorePosts([post])
}

function restoreSelected() {
  return restorePosts(items.value.filter(p => table.isSelected(p)))
}

// ── Permanent delete ────────────────────────────────────────────────────────

const destroyAction = useConfirmAction<TrashedPost[]>()

function askDestroyOne(post: TrashedPost) {
  destroyAction.request([post])
}

function askDestroySelected() {
  const toDestroy = table.selectedRows.value
  if (toDestroy.length > 0) destroyAction.request(toDestroy)
}

async function executeDestroy() {
  try {
    await destroyAction.execute(posts => applyTrashAction(posts, destroyTrashedPost))
  } catch (e: unknown) {
    actionError.value = toErrorMessage(e, 'Delete failed')
    const pending = destroyAction.pending.value
    if (pending) {
      const remainingKeys = new Set(items.value.map(itemKey))
      const remaining = pending.filter(post => remainingKeys.has(itemKey(post)))
      destroyAction.pending.value = remaining.length > 0 ? remaining : null
    }
  }
}
</script>

<template>
  <PageHeader :title="t('pages.trashPage.title')" :count="loading || loadError ? undefined : headerCount" />

  <div class="flex-1 overflow-y-auto p-8">
    <ErrorBanner v-if="loadError || actionError" :message="loadError || actionError" :dismissible="false" />

    <!-- Loading -->
    <LoadingPlaceholder v-if="loading" :text="t('pages.trashPage.loading')" />

    <template v-else-if="!loadError">
      <DataTable
        selectable
        :rows="table.rows.value"
        :key-fn="itemKey"
        :columns="table.visibleColumns.value"
        :sort="table.sort.value"
        :page="table.page.value"
        :total-pages="table.totalPages.value"
        :has-next="table.hasNext.value"
        :has-prev="table.hasPrev.value"
        :total-count="table.filtered.value.length"
        :selected="table.selected.value"
        :all-selected="table.allSelected.value"
        :some-selected="table.someSelected.value"
        @sort="table.toggleSort"
        @next-page="table.nextPage"
        @prev-page="table.prevPage"
        @select="table.toggle"
        @select-all="table.toggleAll"
      >
        <template #toolbar>
          <DataTableToolbar
            v-model:search="table.search.value"
            :active-filter-count="activeFilterCount"
            :selected-count="table.selected.value.size"
            :expanded-placeholder="t('pages.trashPage.searchPlaceholder')"
            @clear-selection="table.clear"
          >
            <template #filters>
              <OptionSelect v-model="loc.space.value" :options="spaceFilterOptions" :placeholder="t('pages.trashPage.filterSpace')" :aria-label="t('pages.trashPage.filterSpace')" icon="i-carbon-folder" :clearable="false" />
              <SearchSelect v-model="loc.categories.value" :options="loc.categoryOptions.value" :placeholder="t('pages.trashPage.filterCategory')" :disabled="!loc.space.value" multiple multi-display="dropdown" icon="i-carbon-category" />
              <DateFilterSelect :filter="dateFilter" :placeholder="t('pages.trashPage.filterAnyTime')" :range-label="t('pages.trashPage.customRange')" icon="i-carbon-calendar" />
            </template>
            <template #bulkActions>
              <button class="btn-secondary" :disabled="restoring" @click="restoreSelected">
                <span class="i-carbon-undo" aria-hidden="true" />
                {{ t('pages.trashPage.restore') }}
              </button>
              <button class="btn-danger" @click="askDestroySelected">
                <span class="i-carbon-trash-can" aria-hidden="true" />
                {{ t('pages.trashPage.deletePermanently') }}
              </button>
            </template>
          </DataTableToolbar>
        </template>

        <template #row="{ row }">
          <td class="px-4 py-2.5">
            <span class="font-medium text-admin-fg">{{ row.title }}</span>
            <div v-if="row.tags?.length" class="flex flex-wrap gap-1 mt-0.5">
              <span
                v-for="tag in row.tags"
                :key="tag"
                class="inline-block px-1.5 py-0.5 rounded text-xs bg-admin-surface text-admin-muted"
              >{{ tag }}</span>
            </div>
          </td>
          <td class="px-4 py-2.5 text-xs text-admin-muted" :title="locationPath(row)">
            {{ locationLabel(row) }}
          </td>
          <td class="px-4 py-2.5 text-admin-muted text-xs" :title="dateTime(row.deleted_at)">
            {{ date(row.deleted_at) }}
          </td>
          <td class="px-4 py-2.5 text-right">
            <div class="flex items-center justify-end gap-2">
              <button class="btn-secondary" :disabled="restoring" @click="restoreOne(row)">
                <span class="i-carbon-undo" aria-hidden="true" />
                {{ t('pages.trashPage.restore') }}
              </button>
              <RowMenu
                :label="t('common.actions')"
                :items="[{ id: 'destroy', label: t('pages.trashPage.deletePermanently'), icon: 'i-carbon-trash-can', danger: true }]"
                @select="askDestroyOne(row)"
              />
            </div>
          </td>
        </template>

        <template #card="{ row, selected }">
          <div class="flex items-center justify-between mb-2">
            <div class="flex items-center gap-2">
              <input
                v-if="selected !== undefined"
                type="checkbox"
                class="rounded border-admin-border"
                :checked="selected"
                @click.stop
                @change="table.toggle(row)"
              />
              <span class="font-medium text-sm text-admin-fg">{{ row.title }}</span>
            </div>
            <span class="text-xs text-admin-muted" :title="dateTime(row.deleted_at)">{{ date(row.deleted_at) }}</span>
          </div>
          <div v-if="row.tags?.length" class="flex flex-wrap gap-1 mb-2">
            <span
              v-for="tag in row.tags"
              :key="tag"
              class="px-1.5 py-0.5 rounded text-xs bg-admin-surface text-admin-muted"
            >{{ tag }}</span>
          </div>
          <div class="data-card-field">
            <span class="data-card-label">{{ t('pages.trashPage.cardLocation') }}</span>
            <span class="data-card-value" :title="locationPath(row)">{{ locationLabel(row) }}</span>
          </div>
          <div class="trash-card-actions flex gap-2 mt-2.5 pt-2 border-t border-admin-border">
            <button class="btn-secondary" :disabled="restoring" @click.stop="restoreOne(row)">{{ t('pages.trashPage.restore') }}</button>
            <button class="btn-danger" @click.stop="askDestroyOne(row)">{{ t('pages.trashPage.delete') }}</button>
          </div>
        </template>

        <template #empty>
          <EmptyState icon="i-carbon-trash-can">
            {{ t('pages.trashPage.empty') }}
          </EmptyState>
        </template>
      </DataTable>
    </template>
  </div>

  <!-- Permanent delete confirmation -->
  <ConfirmModal
    v-if="destroyAction.pending.value"
    :title="destroyAction.pending.value.length === 1 ? t('pages.trashPage.deleteModal.titleOne') : t('pages.trashPage.deleteModal.titleMany', { n: destroyAction.pending.value.length })"
    :message="destroyAction.pending.value.length === 1
      ? t('pages.trashPage.deleteModal.messageOne', { title: destroyAction.pending.value[0]!.title })
      : t('pages.trashPage.deleteModal.messageMany', { n: destroyAction.pending.value.length })"
    :confirm-label="t('pages.trashPage.deletePermanently')"
    :loading="destroyAction.loading.value"
    @confirm="executeDestroy"
    @cancel="destroyAction.cancel"
  />
</template>

<style scoped>
/* Card actions share the card width and are 44 px high. */
.trash-card-actions > button {
  flex: 1; min-height: 44px; display: inline-flex; align-items: center; justify-content: center;
}
</style>
