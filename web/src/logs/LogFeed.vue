<script setup lang="ts">
import { computed, ref, toRef } from 'vue'
import { useI18n } from 'vue-i18n'
import { useUiDates } from '@/composables/useUiDates'
import DataTable from '@/components/ui/DataTable.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import Badge from '@/components/ui/Badge.vue'
import { useTableSort, type ColumnDef } from '@/composables/useDataTable'
import { LOG_CATEGORIES, categoryLabelKey } from './logEntry'
import type { LogEntry, LogAction, LogCategory, LogSeverity } from './logEntry'

const props = withDefaults(defineProps<{
  entries: LogEntry[]
  pendingEntryIds?: string[]
}>(), {
  pendingEntryIds: () => [],
})

const emit = defineEmits<{
  action: [payload: { action: LogAction; entry: LogEntry }]
}>()

const { t } = useI18n()
const { date, dateTime } = useUiDates()
const columns = computed<ColumnDef[]>(() => [
  { key: 'at', label: t('ui.logFeed.time') },
  { key: 'severity', label: t('pages.logsPage.severity'), sortable: false },
  { key: 'category', label: t('pages.logsPage.category') },
  { key: 'actor', label: t('ui.logFeed.actor') },
  { key: 'summary', label: t('ui.logFeed.message') },
])
const { sort, toggleSort, sorted } = useTableSort(toRef(props, 'entries'), { column: 'at', direction: 'desc' })
const entryKey = (entry: LogEntry) => entry.id

// Keep expansion attached to an entry when sorting or filtering the table.
const expanded = ref(new Set<string>())

function toggle(entry: LogEntry) {
  const next = new Set(expanded.value)
  if (next.has(entry.id)) next.delete(entry.id)
  else next.add(entry.id)
  expanded.value = next
}

const SEVERITY_DOT: Record<LogSeverity, string> = {
  info: 'bg-slate-400',
  notice: 'bg-blue-500', // theme-token-allow: categorical severity colour, not chrome
  warning: 'bg-amber-500',
  error: 'bg-red-500',
}
const SEVERITY_LABEL: Record<LogSeverity, string> = {
  info: 'pages.logsPage.severityInfo',
  notice: 'pages.logsPage.severityNotice',
  warning: 'pages.logsPage.severityWarning',
  error: 'pages.logsPage.severityError',
}

function categoryMeta(category: LogCategory) {
  return LOG_CATEGORIES.find(c => c.key === category)
}

const CATEGORY_BADGE_VARIANT: Record<LogCategory, string> = {
  audit: 'indigo', firewall: 'rose', honeypot: 'amber', encode: 'violet',
}

function actionLabel(action: LogAction): string {
  switch (action.type) {
    case 'move-to-allowlist': return t('ui.logFeed.moveToAllowlist')
    case 'unblock-honeypot': return t('settings.botProtectionSettings.honeypot.unblock')
    case 'link': return action.label
  }
}

const MINUTE = 60_000
const HOUR = 60 * MINUTE
const DAY = 24 * HOUR

function timeAgo(at: number): string {
  const diff = Date.now() - at
  if (diff < MINUTE) return t('ui.logFeed.justNow')
  if (diff < HOUR) return t('ui.logFeed.minutesAgo', { n: Math.floor(diff / MINUTE) })
  if (diff < DAY) return t('ui.logFeed.hoursAgo', { n: Math.floor(diff / HOUR) })
  const days = Math.floor(diff / DAY)
  if (days < 7) return t('ui.logFeed.daysAgo', { n: days })
  return date(at / 1000)
}

function absoluteTime(at: number): string {
  return dateTime(at / 1000)
}
</script>

<template>
  <DataTable
    :rows="sorted"
    :columns="columns"
    :sort="sort"
    :key-fn="entryKey"
    :expanded="expanded"
    @sort="toggleSort"
    @toggle-expand="toggle"
  >
    <template #row="{ row: entry }">
      <td class="px-4 py-3 text-xs text-admin-muted whitespace-nowrap align-top">
        <time :datetime="new Date(entry.at).toISOString()" :title="absoluteTime(entry.at)">{{ timeAgo(entry.at) }}</time>
      </td>
      <td class="px-4 py-3 text-xs text-admin-fg align-top">
        <span class="inline-flex items-center gap-2 whitespace-nowrap">
          <span class="w-2 h-2 rounded-full shrink-0" :class="SEVERITY_DOT[entry.severity]" aria-hidden="true" />
          {{ t(SEVERITY_LABEL[entry.severity]) }}
        </span>
      </td>
      <td class="px-4 py-3 align-top">
        <Badge :variant="CATEGORY_BADGE_VARIANT[entry.category]">
          <span :class="categoryMeta(entry.category)?.icon" class="text-xs" aria-hidden="true" />
          {{ t(categoryLabelKey(entry.category)) }}
        </Badge>
      </td>
      <td class="px-4 py-3 text-xs text-admin-muted align-top">
        <span class="block min-w-20 max-w-48 break-words" :class="['firewall', 'honeypot'].includes(entry.category) && 'font-mono'">{{ entry.actor }}</span>
      </td>
      <td class="px-4 py-3 w-full align-top">
        <button
          type="button"
          class="flex items-start gap-3 w-full min-w-56 p-0 text-left text-sm text-admin-fg bg-transparent border-none cursor-pointer rounded focus-visible:outline-2 focus-visible:outline-admin-accent"
          :aria-expanded="expanded.has(entry.id)"
          :aria-controls="`log-detail-${entry.id}`"
          @click.stop="toggle(entry)"
        >
          <span class="flex-1 min-w-0 break-words">{{ entry.summary }}</span>
          <span class="i-carbon-chevron-right shrink-0 mt-0.5 text-admin-muted transition-transform" :class="{ 'rotate-90': expanded.has(entry.id) }" aria-hidden="true" />
        </button>
      </td>
    </template>

    <template #card="{ row: entry }">
      <button
        type="button"
        class="block w-full p-0 text-left bg-transparent border-none cursor-pointer rounded focus-visible:outline-2 focus-visible:outline-admin-accent"
        :aria-expanded="expanded.has(entry.id)"
        :aria-controls="`log-detail-${entry.id}`"
        @click.stop="toggle(entry)"
      >
        <span class="flex flex-wrap items-center gap-x-3 gap-y-2 text-xs text-admin-muted">
          <Badge :variant="CATEGORY_BADGE_VARIANT[entry.category]">
            <span :class="categoryMeta(entry.category)?.icon" class="text-xs" aria-hidden="true" />
            {{ t(categoryLabelKey(entry.category)) }}
          </Badge>
          <span class="inline-flex items-center gap-1.5">
            <span class="w-2 h-2 rounded-full shrink-0" :class="SEVERITY_DOT[entry.severity]" aria-hidden="true" />
            {{ t(SEVERITY_LABEL[entry.severity]) }}
          </span>
          <time class="ml-auto" :datetime="new Date(entry.at).toISOString()" :title="absoluteTime(entry.at)">{{ timeAgo(entry.at) }}</time>
        </span>
        <span class="flex items-start gap-2 mt-3 text-sm text-admin-fg">
          <span class="flex-1 min-w-0 break-words">{{ entry.summary }}</span>
          <span class="i-carbon-chevron-right shrink-0 mt-0.5 text-admin-muted transition-transform" :class="{ 'rotate-90': expanded.has(entry.id) }" aria-hidden="true" />
        </span>
        <span class="block mt-2 text-xs text-admin-muted break-words">{{ t('ui.logFeed.actor') }}: {{ entry.actor }}</span>
      </button>
    </template>

    <template #details="{ row: entry }">
      <div :id="`log-detail-${entry.id}`" data-testid="log-detail" class="p-4 bg-admin-bg flex flex-wrap gap-4 items-start" @click.stop>
        <dl class="m-0 grid grid-cols-[repeat(auto-fit,minmax(120px,1fr))] gap-x-5 gap-y-3 flex-1 min-w-0">
          <div v-for="field in entry.detail" :key="field.key" class="min-w-0">
            <dt class="text-[10px] uppercase tracking-wide font-semibold text-admin-muted break-words">{{ field.key }}</dt>
            <dd class="m-0 mt-0.5 text-sm text-admin-fg break-words">{{ field.value }}</dd>
          </div>
        </dl>
        <div v-if="entry.actions.length > 0" class="flex flex-wrap gap-2">
          <button
            v-for="(action, i) in entry.actions"
            :key="i"
            type="button"
            data-testid="log-action"
            class="btn-secondary text-xs px-2.5 py-1.5 text-left"
            :disabled="pendingEntryIds.includes(entry.id)"
            :aria-busy="pendingEntryIds.includes(entry.id)"
            @click.stop="emit('action', { action, entry })"
          >{{ actionLabel(action) }}</button>
        </div>
      </div>
    </template>

    <template #empty>
      <EmptyState data-testid="log-empty" icon="i-carbon-list" compact>{{ t('ui.logFeed.empty') }}</EmptyState>
    </template>
  </DataTable>
</template>
