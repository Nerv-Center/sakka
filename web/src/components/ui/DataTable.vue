<script setup lang="ts" generic="T">
import type { SortState, ColumnDef } from '@/composables/useDataTable'

const props = defineProps<{
  rows: T[]
  columns: ColumnDef[]
  sort?: SortState
  selectable?: boolean
  /** Set of selected row keys (for checkbox checked state) */
  selected?: Set<string>
  /** Key function to get a unique string key from a row */
  keyFn?: (row: T) => string
  allSelected?: boolean
  someSelected?: boolean
  /** Total filtered count (for showing "X of Y") */
  totalCount?: number
  /** Current page info */
  page?: number
  totalPages?: number
  hasNext?: boolean
  hasPrev?: boolean
}>()

defineEmits<{
  sort: [column: string]
  select: [row: T]
  selectAll: []
  nextPage: []
  prevPage: []
}>()
</script>

<template>
  <div class="bg-white border border-gray-200 rounded-lg overflow-hidden">
    <!-- Header slot (search, filters, bulk actions) -->
    <div v-if="$slots.header" class="px-4 py-2.5 border-b border-gray-100">
      <slot name="header" />
    </div>

    <!-- Table -->
    <div class="overflow-x-auto">
      <table class="w-full">
        <thead>
          <tr>
            <th v-if="selectable" class="w-8 pl-4 pr-0 py-2.5">
              <input
                type="checkbox"
                class="rounded border-gray-300"
                :checked="allSelected"
                :indeterminate="someSelected"
                @change="$emit('selectAll')"
              />
            </th>
            <th
              v-for="col in columns"
              :key="col.key"
              class="text-left text-[11px] font-semibold text-gray-400 uppercase tracking-wide px-4 py-2.5 border-b border-gray-100"
              :class="col.sortable !== false && 'cursor-pointer hover:text-gray-600 select-none'"
              @click="col.sortable !== false && $emit('sort', col.key)"
            >
              <span class="flex items-center gap-1">
                {{ col.label }}
                <template v-if="sort?.column === col.key">
                  <div v-if="sort.direction === 'asc'" class="i-carbon-arrow-up text-indigo-500 text-[9px]" />
                  <div v-else-if="sort.direction === 'desc'" class="i-carbon-arrow-down text-indigo-500 text-[9px]" />
                </template>
              </span>
            </th>
          </tr>
        </thead>
        <tbody class="divide-y divide-gray-50">
          <tr
            v-for="(row, i) in rows"
            :key="i"
            class="hover:bg-gray-50 transition-colors"
          >
            <td v-if="selectable" class="w-8 pl-4 pr-0 py-2.5">
              <input
                type="checkbox"
                class="rounded border-gray-300"
                :checked="selected && keyFn ? selected.has(keyFn(row)) : false"
                @change="$emit('select', row)"
              />
            </td>
            <slot name="row" :row="row" :index="i" />
          </tr>
          <tr v-if="rows.length === 0">
            <td :colspan="columns.length + (selectable ? 1 : 0)" class="py-8 text-center">
              <slot name="empty">
                <span class="text-sm text-gray-400">No data.</span>
              </slot>
            </td>
          </tr>
        </tbody>
      </table>
    </div>

    <!-- Footer: pagination -->
    <div
      v-if="totalPages != null && totalPages > 1"
      class="px-4 py-2 border-t border-gray-100 flex items-center justify-between text-xs text-gray-400"
    >
      <span v-if="totalCount != null">{{ totalCount }} total</span>
      <span v-else />
      <div class="flex items-center gap-2">
        <button
          class="px-2 py-1 rounded border-none ring-1 ring-gray-200 disabled:opacity-30 cursor-pointer bg-white hover:bg-gray-50"
          :disabled="!hasPrev"
          @click="$emit('prevPage')"
        >←</button>
        <span>{{ (page ?? 0) + 1 }} / {{ totalPages }}</span>
        <button
          class="px-2 py-1 rounded border-none ring-1 ring-gray-200 disabled:opacity-30 cursor-pointer bg-white hover:bg-gray-50"
          :disabled="!hasNext"
          @click="$emit('nextPage')"
        >→</button>
      </div>
    </div>
  </div>
</template>
