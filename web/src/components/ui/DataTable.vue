<script setup lang="ts" generic="T">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { SortState, ColumnDef } from '@/composables/useDataTable'
import { useBreakpoint } from '@/composables/useBreakpoint'
import EmptyState from '@/components/ui/EmptyState.vue'

const { t } = useI18n()

const props = defineProps<{
  rows: T[]
  columns: ColumnDef[]
  /** A containing surface may need cards before the viewport breakpoint. */
  layout?: 'auto' | 'table' | 'cards'
  sort?: SortState
  selectable?: boolean
  selected?: Set<string>
  /** Expanded row keys; supply keyFn and the details slot to enable expansion. */
  expanded?: Set<string>
  keyFn?: (row: T) => string
  allSelected?: boolean
  someSelected?: boolean
  totalCount?: number
  page?: number
  totalPages?: number
  hasNext?: boolean
  hasPrev?: boolean
}>()

const emit = defineEmits<{
  sort: [column: string]
  select: [row: T]
  selectAll: []
  toggleExpand: [row: T]
  nextPage: []
  prevPage: []
}>()

const narrowViewport = useBreakpoint('(max-width: 767px)')
const isMobile = computed(() => props.layout === 'cards' || (props.layout !== 'table' && narrowViewport.value))

const sortableColumns = computed(() => props.columns.filter(c => c.sortable !== false))
const singleSortedColumn = computed(() => {
  const [column] = sortableColumns.value
  const sort = props.sort
  if (sortableColumns.value.length === 1 && sort?.direction && sort.column === column?.key) return column
  return undefined
})

function onMobileSortChange(e: Event) {
  const value = (e.target as HTMLSelectElement).value
  if (!value) return
  emit('sort', singleSortedColumn.value?.key ?? value)
}

function isRowExpanded(row: T): boolean {
  return !!(props.expanded && props.keyFn && props.expanded.has(props.keyFn(row)))
}

function onRowClick(row: T) {
  if (props.expanded && props.keyFn) emit('toggleExpand', row)
}

function isRowSelected(row: T): boolean {
  return !!(props.selected && props.keyFn && props.selected.has(props.keyFn(row)))
}
</script>

<template>
  <div class="table-card">
    <!-- Header slot (legacy) -->
    <div v-if="$slots.header" class="px-4 py-2.5 border-b border-admin-border">
      <slot name="header" />
    </div>

    <!-- Toolbar slot (hosts DataTableToolbar) -->
    <div v-if="$slots.toolbar" class="px-4 py-3 border-b border-admin-border">
      <slot name="toolbar" />
    </div>

    <!-- ══ Desktop: table ══ -->
    <template v-if="!isMobile">
      <div class="overflow-x-auto">
        <!-- The browser default separates cells by 2px; a click in that gap
             reaches the table instead of the row. -->
        <table class="w-full border-collapse">
          <thead>
            <tr>
              <th v-if="selectable" class="w-8 pl-4 pr-0 py-2.5 border-b border-b-solid border-admin-border">
                <input
                  type="checkbox"
                  class="rounded border-admin-border"
                  :checked="allSelected"
                  :indeterminate="someSelected"
                  @change="$emit('selectAll')"
                />
              </th>
              <th
                v-for="col in columns"
                :key="col.key"
                class="text-left text-[11px] font-semibold text-admin-muted uppercase tracking-wide px-4 py-2.5 border-b border-b-solid border-admin-border"
                scope="col"
                :aria-sort="sort?.column === col.key && sort.direction ? (sort.direction === 'asc' ? 'ascending' : 'descending') : undefined"
              >
                <component
                  :is="col.sortable !== false ? 'button' : 'span'"
                  :type="col.sortable !== false ? 'button' : undefined"
                  class="flex items-center gap-1 text-left text-inherit [font:inherit] uppercase tracking-wide p-0 border-none bg-transparent"
                  :class="col.sortable !== false && 'cursor-pointer hover:text-admin-fg'"
                  @click="col.sortable !== false && $emit('sort', col.key)"
                >
                  {{ col.label }}
                  <template v-if="sort?.column === col.key">
                    <div v-if="sort.direction === 'asc'" class="i-carbon-arrow-up text-admin-accent text-[9px]" />
                    <div v-else-if="sort.direction === 'desc'" class="i-carbon-arrow-down text-admin-accent text-[9px]" />
                  </template>
                </component>
              </th>
            </tr>
          </thead>
          <tbody>
            <template v-for="(row, i) in rows" :key="keyFn ? keyFn(row) : i">
              <tr
                :data-row-key="keyFn?.(row)"
                :aria-expanded="expanded ? isRowExpanded(row) : undefined"
                class="border-t border-t-solid border-admin-border first:border-t-none hover:bg-admin-accent-soft transition-colors"
                :class="expanded && 'cursor-pointer'"
                @click="onRowClick(row)"
              >
                <td v-if="selectable" class="w-8 pl-4 pr-0 py-2.5">
                  <input
                    type="checkbox"
                    class="rounded border-admin-border"
                    :checked="isRowSelected(row)"
                    @click.stop
                    @change="$emit('select', row)"
                  />
                </td>
                <slot name="row" :row="row" :index="i" />
              </tr>
              <tr v-if="$slots.details && isRowExpanded(row)" class="border-t border-t-solid border-admin-border">
                <td :colspan="columns.length + (selectable ? 1 : 0)" class="p-0">
                  <slot name="details" :row="row" :index="i" />
                </td>
              </tr>
            </template>
            <tr v-if="rows.length === 0">
              <td :colspan="columns.length + (selectable ? 1 : 0)" class="py-8 text-center">
                <slot name="empty">
                  <EmptyState compact>{{ t('ui.dataTable.noData') }}</EmptyState>
                </slot>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </template>

    <!-- ══ Mobile: card list ══ -->
    <template v-else>
      <!-- Sort bar: only when there is something to sort or select -->
      <div v-if="sortableColumns.length || selectable" class="px-3 py-2.5 flex items-center gap-2 text-xs text-admin-muted border-b border-admin-border">
        <span>{{ t('ui.dataTable.sortBy') }}</span>
        <select
          class="text-xs py-1 px-2 rounded-md ring-1 ring-admin-border border-none bg-admin-surface text-admin-fg cursor-pointer"
          :value="singleSortedColumn ? sort?.direction : sort?.column ?? ''"
          :aria-label="t('ui.dataTable.sortBy')"
          @change="onMobileSortChange"
        >
          <template v-if="singleSortedColumn">
            <option value="asc">{{ singleSortedColumn.label }} ↑</option>
            <option value="desc">{{ singleSortedColumn.label }} ↓</option>
          </template>
          <template v-else>
            <option v-for="col in sortableColumns" :key="col.key" :value="col.key">
              {{ col.label }}{{ sort?.column === col.key ? (sort.direction === 'desc' ? ' \u2193' : ' \u2191') : '' }}
            </option>
          </template>
        </select>
        <span
          v-if="selectable"
          class="ml-auto text-admin-accent font-medium cursor-pointer select-none"
          @click="$emit('selectAll')"
        >
          {{ allSelected || someSelected ? t('ui.dataTable.deselectAll') : t('ui.dataTable.selectAll') }}
        </span>
      </div>

      <!-- Cards -->
      <div class="p-3 flex flex-col gap-2">
        <div
          v-for="(row, i) in rows"
          :key="keyFn ? keyFn(row) : i"
          :data-row-key="keyFn?.(row)"
          :aria-expanded="expanded ? isRowExpanded(row) : undefined"
          class="data-card min-w-0"
          :class="[isRowSelected(row) && 'data-card-selected', expanded && 'cursor-pointer']"
          @click="expanded ? onRowClick(row) : selectable && $emit('select', row)"
        >
          <slot name="card" :row="row" :index="i" :selected="isRowSelected(row)">
            <!-- Auto-fallback: label:value from columns -->
            <div class="data-card-field">
              <template v-for="col in columns" :key="col.key">
                <template v-if="col.label">
                  <span class="data-card-label">{{ col.label }}</span>
                  <span class="data-card-value">{{ (row as Record<string, unknown>)[col.key] ?? '\u2014' }}</span>
                </template>
              </template>
            </div>
          </slot>
          <div v-if="$slots.details && isRowExpanded(row)" class="mt-3" @click.stop>
            <slot name="details" :row="row" :index="i" />
          </div>
        </div>

        <!-- Empty state -->
        <div v-if="rows.length === 0" class="py-8 text-center">
          <slot name="empty">
            <EmptyState compact>{{ t('ui.dataTable.noData') }}</EmptyState>
          </slot>
        </div>
      </div>
    </template>

    <!-- Footer: pagination (shared) -->
    <div
      v-if="totalPages != null && totalPages > 1"
      class="px-4 py-2 border-t border-admin-border flex items-center justify-between text-xs text-admin-muted"
    >
      <span v-if="totalCount != null">{{ t('ui.dataTable.total', { n: totalCount }) }}</span>
      <span v-else />
      <div class="flex items-center gap-2">
        <button
          class="px-2 py-1 rounded border-none ring-1 ring-admin-border disabled:opacity-30 cursor-pointer bg-admin-surface hover:bg-admin-accent-soft"
          :disabled="!hasPrev"
          @click="$emit('prevPage')"
        >&larr;</button>
        <span>{{ (page ?? 0) + 1 }} / {{ totalPages }}</span>
        <button
          class="px-2 py-1 rounded border-none ring-1 ring-admin-border disabled:opacity-30 cursor-pointer bg-admin-surface hover:bg-admin-accent-soft"
          :disabled="!hasNext"
          @click="$emit('nextPage')"
        >&rarr;</button>
      </div>
    </div>
  </div>
</template>
