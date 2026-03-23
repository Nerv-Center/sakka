<script setup lang="ts">
import { ref } from 'vue'
import PageHeader from '@/components/ui/PageHeader.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import Badge from '@/components/ui/Badge.vue'
import { listAudit } from '@/api/client'
import type { AuditEntry } from '@/api/types'
import { usePageLoad } from '@/composables/usePageLoad'

const entries = ref<AuditEntry[]>([])
const error = ref('')

const { loading } = usePageLoad(async () => {
  entries.value = await listAudit(100, 0)
}, error)

function formatDate(ts: number): string {
  const d = new Date(ts * 1000)
  return d.toLocaleString()
}

function actionVariant(action: string): string {
  if (action.includes('delete')) return 'red'
  if (action.includes('create') || action.includes('register')) return 'emerald'
  if (action.includes('update') || action.includes('change')) return 'blue'
  return 'gray'
}
</script>

<template>
  <PageHeader title="Audit Log" subtitle="Activity trail for security-relevant events." />

  <div class="flex-1 overflow-y-auto p-8">
    <LoadingPlaceholder v-if="loading" text="Loading audit log..." />
    <ErrorBanner v-else-if="error" :message="error" @dismiss="error = ''" />

    <EmptyState v-else-if="entries.length === 0" icon="i-carbon-activity">
      No audit events recorded yet.
    </EmptyState>

    <table v-else class="w-full text-sm">
      <thead>
        <tr class="text-left text-xs text-gray-400 uppercase tracking-wide border-b border-gray-100">
          <th class="pb-2 font-medium">Action</th>
          <th class="pb-2 font-medium">Resource</th>
          <th class="pb-2 font-medium">Detail</th>
          <th class="pb-2 font-medium">IP</th>
          <th class="pb-2 font-medium">Time</th>
        </tr>
      </thead>
      <tbody>
        <tr
          v-for="entry in entries"
          :key="entry.id"
          class="border-b border-gray-50 hover:bg-gray-50/50"
        >
          <td class="py-2.5">
            <Badge :variant="actionVariant(entry.action)" size="xs">{{ entry.action }}</Badge>
          </td>
          <td class="py-2.5 text-gray-600">
            <span v-if="entry.resource_type" class="text-xs">
              {{ entry.resource_type }}{{ entry.resource_id ? ': ' + entry.resource_id : '' }}
            </span>
            <span v-else class="text-gray-300">—</span>
          </td>
          <td class="py-2.5 text-xs text-gray-500 max-w-xs truncate">{{ entry.detail ?? '—' }}</td>
          <td class="py-2.5 font-mono text-xs text-gray-400">{{ entry.ip_addr ?? '—' }}</td>
          <td class="py-2.5 text-xs text-gray-400">{{ formatDate(entry.created_at) }}</td>
        </tr>
      </tbody>
    </table>
  </div>
</template>
