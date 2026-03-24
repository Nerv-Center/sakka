<script setup lang="ts">
import { ref } from 'vue'
import PageHeader from '@/components/ui/PageHeader.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import Badge from '@/components/ui/Badge.vue'
import DataTable from '@/components/ui/DataTable.vue'
import { useDataTable, type ColumnDef } from '@/composables/useDataTable'
import { listAudit } from '@/api/client'
import type { AuditEntry } from '@/api/types'
import { usePageLoad } from '@/composables/usePageLoad'

const entries = ref<AuditEntry[]>([])
const error = ref('')

const { loading } = usePageLoad(async () => {
  entries.value = await listAudit(500, 0)
}, error)

const columns: ColumnDef[] = [
  { key: 'action', label: 'Action', sortable: true },
  { key: 'resource_type', label: 'Resource', sortable: true },
  { key: 'detail', label: 'Detail', sortable: false },
  { key: 'ip_addr', label: 'IP', sortable: true },
  { key: 'created_at', label: 'Time', sortable: true },
]

const table = useDataTable<AuditEntry>({
  rows: entries,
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
      <!-- Search -->
      <div class="mb-4">
        <input
          v-model="table.search.value"
          type="text"
          placeholder="Search events..."
          class="w-full max-w-sm px-3 py-1.5 text-sm border border-gray-200 rounded-md focus:outline-none focus:ring-2 focus:ring-indigo-500/30 focus:border-indigo-400"
        />
      </div>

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
        <template #row="{ row }">
          <td class="px-4 py-2.5">
            <Badge :variant="actionVariant(row.action)" size="xs">{{ row.action }}</Badge>
          </td>
          <td class="px-4 py-2.5 text-gray-600">
            <span v-if="row.resource_type" class="text-xs">
              {{ row.resource_type }}{{ row.resource_id ? ': ' + row.resource_id : '' }}
            </span>
            <span v-else class="text-gray-300">&mdash;</span>
          </td>
          <td class="px-4 py-2.5 text-xs text-gray-500 max-w-xs truncate">{{ row.detail ?? '&mdash;' }}</td>
          <td class="px-4 py-2.5 font-mono text-xs text-gray-400">{{ row.ip_addr ?? '&mdash;' }}</td>
          <td class="px-4 py-2.5 text-xs text-gray-400">{{ formatDate(row.created_at) }}</td>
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
