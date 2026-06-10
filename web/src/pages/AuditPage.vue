<script setup lang="ts">
import { ref, computed } from 'vue'
import PageHeader from '@/components/ui/PageHeader.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import Badge from '@/components/ui/Badge.vue'
import DataTable from '@/components/ui/DataTable.vue'
import DataTableToolbar from '@/components/ui/DataTableToolbar.vue'
import OptionSelect from '@/components/ui/OptionSelect.vue'
import { useDataTable, type ColumnDef } from '@/composables/useDataTable'
import { useTableFilters } from '@/composables/useTableFilters'
import { useDateFilter } from '@/composables/useDateFilter'
import { listAudit } from '@/api/client'
import type { AuditEntry } from '@/api/types'
import { usePageLoad } from '@/composables/usePageLoad'

const entries = ref<AuditEntry[]>([])
const error = ref('')

const { loading } = usePageLoad(async () => {
  entries.value = await listAudit(500, 0)
}, error)

// ── Filters ────────────────────────────────────────────────────────────────

const filterCategory = ref('')
const categoryOptions = computed(() => {
  const prefixes = new Set(entries.value.map(e => e.action.split('.')[0]!))
  return [...prefixes].sort().map(p => ({ value: p, label: p }))
})

const dateFilter = useDateFilter([
  { value: '1', label: 'Last 24 hours', days: 1 },
  { value: '7', label: 'Last 7 days', days: 7 },
  { value: '30', label: 'Last 30 days', days: 30 },
  { value: '90', label: 'Last 90 days', days: 90 },
])
const dateSelectRef = ref<InstanceType<typeof OptionSelect> | null>(null)

function onCustomRangeChange() {
  if (dateFilter.applyCustomRange()) dateSelectRef.value?.close()
}

const { filtered: filteredEntries, activeCount: activeFilterCount } = useTableFilters(
  entries,
  [
    {
      key: 'category',
      value: filterCategory,
      predicate: (e, v) => !v || e.action.startsWith(v + '.'),
    },
    {
      key: 'date',
      value: dateFilter.preset,
      predicate: e => dateFilter.matches(new Date(e.created_at * 1000).toISOString()),
      isActive: () => dateFilter.active.value,
    },
  ],
)

// ── DataTable ──────────────────────────────────────────────────────────────

const columns: ColumnDef[] = [
  { key: 'action', label: 'Action', sortable: true },
  { key: 'resource_type', label: 'Resource', sortable: true },
  { key: 'ip_addr', label: 'IP', sortable: true },
  { key: 'created_at', label: 'Time', sortable: true },
]

const table = useDataTable<AuditEntry>({
  rows: filteredEntries,
  columns,
  keyFn: r => String(r.id),
  searchFields: ['action', 'resource_type', 'resource_id', 'detail', 'ip_addr'],
  defaultSort: { column: 'created_at', direction: 'desc' },
  pageSize: 50,
})

function formatDate(ts: number): string {
  const d = new Date(ts * 1000)
  return d.toLocaleString()
}

function actionVariant(action: string): string {
  if (action.includes('delete')) return 'red'
  if (action.includes('create') || action.includes('register')) return 'emerald'
  if (action.includes('update') || action.includes('change')) return 'blue'
  if (action.includes('login')) return 'indigo'
  if (action.includes('logout')) return 'gray'
  return 'gray'
}
</script>

<template>
  <PageHeader title="Audit Log" subtitle="Activity trail for security-relevant events." />

  <div class="flex-1 overflow-y-auto p-8">
    <LoadingPlaceholder v-if="loading" text="Loading audit log..." />
    <ErrorBanner v-else-if="error" :message="error" @dismiss="error = ''" />

    <template v-else>
      <DataTable
        :rows="table.rows.value"
        :columns="table.visibleColumns.value"
        :sort="table.sort.value"
        :page="table.page.value"
        :total-pages="table.totalPages.value"
        :has-next="table.hasNext.value"
        :has-prev="table.hasPrev.value"
        :total-count="table.filtered.value.length"
        @sort="table.toggleSort"
        @next-page="table.nextPage"
        @prev-page="table.prevPage"
      >
        <template #toolbar>
          <DataTableToolbar
            v-model:search="table.search.value"
            :active-filter-count="activeFilterCount"
            expanded-placeholder="Search events..."
          >
            <template #filters>
              <OptionSelect v-model="filterCategory" :options="categoryOptions" placeholder="All actions" icon="i-carbon-activity" />
              <OptionSelect ref="dateSelectRef" v-model="dateFilter.preset.value" :options="dateFilter.presets" :label="dateFilter.label.value" placeholder="Any time" icon="i-carbon-calendar">
                <template #footer>
                  <div class="text-[11px] text-admin-muted font-medium mb-1.5">Custom range</div>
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
          </DataTableToolbar>
        </template>

        <template #row="{ row }">
          <td class="px-4 py-2.5">
            <Badge :variant="actionVariant(row.action)" size="xs">{{ row.action }}</Badge>
          </td>
          <td class="px-4 py-2.5">
            <template v-if="row.resource_type">
              <span class="text-xs text-admin-muted">{{ row.resource_type }}{{ row.resource_id ? ': ' + row.resource_id : '' }}</span>
              <div v-if="row.detail" class="text-[11px] text-admin-muted mt-0.5">{{ row.detail }}</div>
            </template>
            <span v-else-if="row.detail" class="text-xs text-admin-muted">{{ row.detail }}</span>
            <span v-else class="text-admin-muted">&mdash;</span>
          </td>
          <td class="px-4 py-2.5 font-mono text-xs text-admin-muted">{{ row.ip_addr ?? '&mdash;' }}</td>
          <td class="px-4 py-2.5 text-xs text-admin-muted">{{ formatDate(row.created_at) }}</td>
        </template>

        <template #card="{ row }">
          <div class="flex items-center justify-between mb-1.5">
            <Badge :variant="actionVariant(row.action)" size="xs">{{ row.action }}</Badge>
            <span class="text-xs text-admin-muted">{{ formatDate(row.created_at) }}</span>
          </div>
          <div class="data-card-field">
            <template v-if="row.resource_type">
              <span class="data-card-label">Resource</span>
              <span class="data-card-value">{{ row.resource_type }}{{ row.resource_id ? ': ' + row.resource_id : '' }}</span>
            </template>
            <template v-if="row.detail">
              <span class="data-card-label">Detail</span>
              <span class="data-card-value">{{ row.detail }}</span>
            </template>
            <template v-if="row.ip_addr">
              <span class="data-card-label">IP</span>
              <span class="data-card-value font-mono">{{ row.ip_addr }}</span>
            </template>
          </div>
        </template>

        <template #empty>
          <EmptyState icon="i-carbon-activity">
            No audit events recorded yet.
          </EmptyState>
        </template>
      </DataTable>
    </template>
  </div>
</template>
