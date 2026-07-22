<script setup lang="ts">
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import EmptyState from '@/components/ui/EmptyState.vue'
import Badge from '@/components/ui/Badge.vue'
import { LOG_CATEGORIES, categoryLabelKey } from './logEntry'
import type { LogEntry, LogAction, LogCategory, LogSeverity } from './logEntry'

defineProps<{
  entries: LogEntry[]
}>()

const emit = defineEmits<{
  action: [payload: { action: LogAction; entry: LogEntry }]
}>()

const { t } = useI18n()

// Ids of rows currently showing their detail region. A Set (not a single
// id) because more than one row can be open at once.
const expanded = ref(new Set<string>())

function toggle(id: string) {
  const next = new Set(expanded.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  expanded.value = next
}

function isExpanded(id: string): boolean {
  return expanded.value.has(id)
}

const SEVERITY_DOT: Record<LogSeverity, string> = {
  info: 'bg-slate-400',
  notice: 'bg-blue-500', // theme-token-allow: severity dot is a categorical/data colour (like Badge's variant palette), not chrome
  warning: 'bg-amber-500',
  error: 'bg-red-500',
}

function severityDotClass(severity: LogSeverity): string {
  return SEVERITY_DOT[severity] ?? SEVERITY_DOT.info
}

function categoryMeta(category: LogCategory) {
  return LOG_CATEGORIES.find(c => c.key === category)
}

// Category identity colors — distinct from the 3 semantic admin badge slots
// (warning/danger/success on Badge.vue's TOKEN_DRIVEN path). A mixed feed
// interleaves all four sources, so each category gets its own hue to scan
// by color, not just by label text.
const CATEGORY_BADGE_VARIANT: Record<LogCategory, string> = {
  audit: 'indigo',
  firewall: 'rose',
  honeypot: 'amber',
  encode: 'violet',
}

// Firewall/honeypot actors are IPv4 addresses; render those in monospace
// like the rest of the app does for IPs.
const IPV4_RE = /^\d{1,3}(?:\.\d{1,3}){3}$/

function looksLikeIp(actor: string): boolean {
  return IPV4_RE.test(actor)
}

function actionLabel(action: LogAction): string {
  switch (action.type) {
    case 'move-to-allowlist':
      return t('ui.logFeed.moveToAllowlist')
    case 'link':
      return action.label
  }
}

function handleAction(action: LogAction, entry: LogEntry) {
  emit('action', { action, entry })
}

const MINUTE = 60_000
const HOUR = 60 * MINUTE
const DAY = 24 * HOUR

/** Compact relative-time label; falls back to a locale date past a week. */
function timeAgo(at: number): string {
  const diff = Date.now() - at
  if (diff < MINUTE) return t('ui.logFeed.justNow')
  if (diff < HOUR) return t('ui.logFeed.minutesAgo', { n: Math.floor(diff / MINUTE) })
  if (diff < DAY) return t('ui.logFeed.hoursAgo', { n: Math.floor(diff / HOUR) })
  const days = Math.floor(diff / DAY)
  if (days < 7) return t('ui.logFeed.daysAgo', { n: days })
  return new Date(at).toLocaleDateString()
}

function absoluteTime(at: number): string {
  return new Date(at).toLocaleString()
}
</script>

<template>
  <div class="bg-admin-surface border border-admin-border rounded-lg overflow-hidden">
    <EmptyState v-if="entries.length === 0" data-testid="log-empty" icon="i-carbon-list" compact>
      {{ t('ui.logFeed.empty') }}
    </EmptyState>

    <div v-else class="divide-y divide-admin-border">
      <template v-for="entry in entries" :key="entry.id">
        <button
          type="button"
          data-testid="log-row"
          class="w-full grid grid-cols-[20px_128px_96px_160px_1fr_30px] items-center gap-3 px-4 py-2.5 text-left bg-transparent border-none cursor-pointer transition-colors hover:bg-admin-accent-soft focus:outline-none focus-visible:ring-2 focus-visible:ring-admin-accent focus-visible:ring-inset"
          :aria-expanded="isExpanded(entry.id)"
          @click="toggle(entry.id)"
        >
          <span class="w-2 h-2 rounded-full" :class="severityDotClass(entry.severity)" />

          <span class="min-w-0 truncate whitespace-nowrap text-xs text-admin-muted" :title="absoluteTime(entry.at)">
            {{ timeAgo(entry.at) }}
          </span>

          <Badge :variant="CATEGORY_BADGE_VARIANT[entry.category]">
            <span :class="categoryMeta(entry.category)?.icon" class="text-xs" />
            {{ t(categoryLabelKey(entry.category)) }}
          </Badge>

          <span
            class="min-w-0 truncate text-xs"
            :class="looksLikeIp(entry.actor) ? 'font-mono text-admin-muted' : 'text-admin-fg'"
          >{{ entry.actor }}</span>

          <span class="min-w-0 truncate text-sm text-admin-fg">{{ entry.summary }}</span>

          <span
            class="i-carbon-chevron-right text-admin-muted transition-transform duration-150"
            :class="{ 'rotate-90': isExpanded(entry.id) }"
          />
        </button>

        <div v-if="isExpanded(entry.id)" class="px-4 pl-9 py-3.5 bg-admin-bg flex flex-wrap gap-6 items-start">
          <div class="grid grid-cols-[repeat(auto-fill,minmax(140px,1fr))] gap-x-5 gap-y-2.5 flex-1 min-w-0">
            <div v-for="field in entry.detail" :key="field.key" class="flex flex-col gap-0.5 min-w-0">
              <span class="text-[10px] uppercase tracking-wide font-semibold text-admin-muted">{{ field.key }}</span>
              <span class="text-sm text-admin-fg break-words">{{ field.value }}</span>
            </div>
          </div>

          <div v-if="entry.actions.length > 0" class="flex flex-col gap-1.5 shrink-0 min-w-36">
            <button
              v-for="(action, i) in entry.actions"
              :key="i"
              type="button"
              data-testid="log-action"
              class="btn-secondary text-xs px-2.5 py-1.5 text-left"
              @click="handleAction(action, entry)"
            >{{ actionLabel(action) }}</button>
          </div>
        </div>
      </template>
    </div>
  </div>
</template>
