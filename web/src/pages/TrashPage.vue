<script setup lang="ts">
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { listTrash, restorePost, permanentlyDelete } from '@/api/client'
import type { TrashedPost } from '@/api/types'
import PageHeader from '@/components/ui/PageHeader.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import DataTable from '@/components/ui/DataTable.vue'
import DataTableToolbar from '@/components/ui/DataTableToolbar.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import OptionSelect from '@/components/ui/OptionSelect.vue'
import { useDataTable, type ColumnDef } from '@/composables/useDataTable'
import { useTableFilters } from '@/composables/useTableFilters'
import { useDateFilter } from '@/composables/useDateFilter'
import { useLocationFilter } from '@/composables/useLocationFilter'
import { useLocale } from '@/composables/useLocale'
import { usePageLoad } from '@/composables/usePageLoad'
import { useConfirmAction } from '@/composables/useConfirmAction'
import { toErrorMessage } from '@/utils/error'

const { t } = useI18n()
const { formatRelative } = useLocale()

const items = ref<TrashedPost[]>([])
const error = ref('')

const { loading } = usePageLoad(async () => {
  items.value = await listTrash()
}, error)

const headerCount = computed(() => t('pages.trashPage.headerCount', { n: items.value.length }))

const loc = useLocationFilter(items, p => p.space, p => p.category)

const dateFilter = useDateFilter([
  { value: '7', label: t('pages.trashPage.date7Days'), days: 7 },
  { value: '30', label: t('pages.trashPage.date30Days'), days: 30 },
  { value: 'older', label: t('pages.trashPage.dateOlder'), days: 30, mode: 'before' },
])
const ageSelectRef = ref<InstanceType<typeof OptionSelect> | null>(null)

function onCustomRangeChange() {
  if (dateFilter.applyCustomRange()) ageSelectRef.value?.close()
}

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
  return `${p.space}/${p.category}/${p.slug}`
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

// ── Restore ─────────────────────────────────────────────────────────────────

const restoring = ref(false)

async function restoreOne(post: TrashedPost) {
  restoring.value = true
  try {
    await restorePost(post.space, post.category, post.slug)
    items.value = items.value.filter(p => itemKey(p) !== itemKey(post))
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Restore failed')
  } finally {
    restoring.value = false
  }
}

async function restoreSelected() {
  restoring.value = true
  try {
    const toRestore = items.value.filter(p => table.isSelected(p))
    for (const p of toRestore) {
      await restorePost(p.space, p.category, p.slug)
    }
    const restoredKeys = new Set(toRestore.map(itemKey))
    items.value = items.value.filter(p => !restoredKeys.has(itemKey(p)))
    table.clear()
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Restore failed')
  } finally {
    restoring.value = false
  }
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
  await destroyAction.execute(async (posts) => {
    try {
      for (const p of posts) {
        await permanentlyDelete(p.space, p.category, p.slug)
      }
      const destroyedKeys = new Set(posts.map(itemKey))
      items.value = items.value.filter(p => !destroyedKeys.has(itemKey(p)))
      table.clear()
    } catch (e: unknown) {
      error.value = toErrorMessage(e, 'Delete failed')
      throw e
    }
  })
}
</script>

<template>
  <PageHeader :title="t('pages.trashPage.title')" :count="headerCount" />

  <div class="flex-1 overflow-y-auto p-8">
    <ErrorBanner v-if="error" :message="error" :dismissible="false" />

    <!-- Loading -->
    <LoadingPlaceholder v-if="loading" :text="t('pages.trashPage.loading')" />

    <template v-else>
      <DataTable
        selectable
        :rows="table.rows.value"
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
              <SearchSelect v-model="loc.space.value" :options="loc.spaceOptions.value" :placeholder="t('pages.trashPage.filterSpace')" icon="i-carbon-folder" />
              <SearchSelect v-model="loc.categories.value" :options="loc.categoryOptions.value" :placeholder="t('pages.trashPage.filterCategory')" :disabled="!loc.space.value" multiple multi-display="dropdown" icon="i-carbon-category" />
              <OptionSelect ref="ageSelectRef" v-model="dateFilter.preset.value" :options="dateFilter.presets" :label="dateFilter.label.value" :placeholder="t('pages.trashPage.filterAnyTime')" icon="i-carbon-calendar">
                <template #footer>
                  <div class="text-[11px] text-admin-muted font-medium mb-1.5">{{ t('pages.trashPage.customRange') }}</div>
                  <div class="flex items-center gap-1.5" @mousedown.stop>
                    <input
                      v-model="dateFilter.customFrom.value"
                      type="date"
                      class="flex-1 min-w-0 px-1.5 py-1 text-[11px] rounded border border-admin-border outline-none focus:border-admin-accent bg-admin-surface text-admin-fg"
                      @change="onCustomRangeChange"
                    >
                    <span class="text-admin-muted text-[10px]">–</span>
                    <input
                      v-model="dateFilter.customTo.value"
                      type="date"
                      class="flex-1 min-w-0 px-1.5 py-1 text-[11px] rounded border border-admin-border outline-none focus:border-admin-accent bg-admin-surface text-admin-fg"
                      @change="onCustomRangeChange"
                    >
                  </div>
                </template>
              </OptionSelect>
            </template>
            <template #bulkActions>
              <button
                class="px-2.5 py-1 text-xs rounded-md bg-emerald-500 text-white hover:bg-emerald-600 cursor-pointer transition-colors border-none flex items-center gap-1"
                :disabled="restoring"
                @click="restoreSelected"
              >
                <div class="i-carbon-undo text-xs"></div>
                {{ t('pages.trashPage.restore') }}
              </button>
              <button
                class="px-2.5 py-1 text-xs rounded-md bg-red-500 text-white hover:bg-red-600 cursor-pointer transition-colors border-none flex items-center gap-1"
                @click="askDestroySelected"
              >
                <div class="i-carbon-trash-can text-xs"></div>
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
          <td class="px-4 py-2.5 font-mono text-xs text-admin-muted">
            {{ row.space }}/{{ row.category }}
          </td>
          <td class="px-4 py-2.5 text-admin-muted text-xs">
            {{ formatRelative(row.deleted_at) }}
          </td>
          <td class="px-4 py-2.5 text-right">
            <div class="flex items-center justify-end gap-0.5">
              <button
                class="text-admin-muted hover:text-emerald-600 bg-transparent border-none cursor-pointer p-1 rounded hover:bg-emerald-50 transition-colors"
                :disabled="restoring"
                :title="t('pages.trashPage.restore')"
                @click="restoreOne(row)"
              >
                <div class="i-carbon-undo block text-sm"></div>
              </button>
              <button
                class="text-admin-muted hover:text-red-500 bg-transparent border-none cursor-pointer p-1 rounded hover:bg-red-50 transition-colors"
                :title="t('pages.trashPage.deletePermanently')"
                @click.stop="askDestroyOne(row)"
              >
                <div class="i-carbon-close block text-sm"></div>
              </button>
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
            <span class="text-xs text-admin-muted">{{ formatRelative(row.deleted_at) }}</span>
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
            <span class="data-card-value font-mono">{{ row.space }}/{{ row.category }}</span>
          </div>
          <div class="flex gap-2 mt-2.5 pt-2 border-t border-admin-border">
            <button
              class="px-2.5 py-1 text-xs rounded-md bg-emerald-50 text-emerald-600 border-none cursor-pointer hover:bg-emerald-100"
              :disabled="restoring"
              @click.stop="restoreOne(row)"
            >{{ t('pages.trashPage.restore') }}</button>
            <button
              class="px-2.5 py-1 text-xs rounded-md bg-red-50 text-red-500 border-none cursor-pointer hover:bg-red-100"
              @click.stop="askDestroyOne(row)"
            >{{ t('pages.trashPage.delete') }}</button>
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
