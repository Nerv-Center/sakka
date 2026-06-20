<script setup lang="ts" generic="T">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { SortState, ColumnDef } from '@/composables/useDataTable'
import { useBreakpoint } from '@/composables/useBreakpoint'

const { t } = useI18n()

const props = defineProps<{
  rows: T[]
  columns: ColumnDef[]
  sort?: SortState
  selectable?: boolean
  selected?: Set<string>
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
  nextPage: []
  prevPage: []
}>()

const isMobile = useBreakpoint('(max-width: 767px)')

const sortableColumns = computed(() => props.columns.filter(c => c.sortable !== false))

function onMobileSortChange(e: Event) {
  const value = (e.target as HTMLSelectElement).value
  if (!value) return
  emit('sort', value)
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
        <table class="w-full">
          <thead>
            <tr>
              <th v-if="selectable" class="w-8 pl-4 pr-0 py-2.5">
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
                class="text-left text-[11px] font-semibold text-admin-muted uppercase tracking-wide px-4 py-2.5 border-b border-admin-border"
                :class="col.sortable !== false && 'cursor-pointer hover:text-admin-fg select-none'"
                @click="col.sortable !== false && $emit('sort', col.key)"
              >
                <span class="flex items-center gap-1">
                  {{ col.label }}
                  <template v-if="sort?.column === col.key">
                    <div v-if="sort.direction === 'asc'" class="i-carbon-arrow-up text-admin-accent text-[9px]" />
                    <div v-else-if="sort.direction === 'desc'" class="i-carbon-arrow-down text-admin-accent text-[9px]" />
                  </template>
                </span>
              </th>
            </tr>
          </thead>
          <tbody class="divide-y divide-admin-border">
            <tr
              v-for="(row, i) in rows"
              :key="i"
              class="hover:bg-admin-accent-soft transition-colors"
            >
              <td v-if="selectable" class="w-8 pl-4 pr-0 py-2.5">
                <input
                  type="checkbox"
                  class="rounded border-admin-border"
                  :checked="isRowSelected(row)"
                  @change="$emit('select', row)"
                />
              </td>
              <slot name="row" :row="row" :index="i" />
            </tr>
            <tr v-if="rows.length === 0">
              <td :colspan="columns.length + (selectable ? 1 : 0)" class="py-8 text-center">
                <slot name="empty">
                  <span class="text-sm text-admin-muted">{{ t('ui.dataTable.noData') }}</span>
                </slot>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </template>

    <!-- ══ Mobile: card list ══ -->
    <template v-else>
      <!-- Sort bar -->
      <div class="px-3 py-2.5 flex items-center gap-2 text-xs text-admin-muted border-b border-admin-border">
        <span>{{ t('ui.dataTable.sortBy') }}</span>
        <select
          class="text-xs py-1 px-2 rounded-md ring-1 ring-admin-border border-none bg-admin-surface text-admin-fg cursor-pointer"
          :value="sort?.column ?? ''"
          @change="onMobileSortChange"
        >
          <option v-for="col in sortableColumns" :key="col.key" :value="col.key">
            {{ col.label }}{{ sort?.column === col.key ? (sort.direction === 'desc' ? ' \u2193' : ' \u2191') : '' }}
          </option>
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
          :key="i"
          class="data-card"
          :class="isRowSelected(row) && 'data-card-selected'"
          @click="selectable && $emit('select', row)"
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
        </div>

        <!-- Empty state -->
        <div v-if="rows.length === 0" class="py-8 text-center">
          <slot name="empty">
            <span class="text-sm text-admin-muted">{{ t('ui.dataTable.noData') }}</span>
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
