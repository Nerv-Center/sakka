<script setup lang="ts">
/**
 * /admin/logs — merges the four independent log-ish feeds (audit trail,
 * firewall connection log, honeypot hits, encode queue) into one filterable
 * feed via the shared LogEntry model (see web/src/logs/logEntry.ts). This
 * page only fetches, merges, filters, and dispatches actions — all
 * source-specific mapping lives in web/src/logs/adapters.ts and all row
 * rendering lives in web/src/logs/LogFeed.vue.
 */
import { ref, computed } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import PageHeader from '@/components/ui/PageHeader.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import MultiSelect from '@/components/ui/MultiSelect.vue'
import OptionSelect from '@/components/ui/OptionSelect.vue'
import LogFeed from '@/logs/LogFeed.vue'
import { LOG_CATEGORIES, categoryLabelKey } from '@/logs/logEntry'
import type { LogEntry, LogCategory, LogAction } from '@/logs/logEntry'
import { auditToLogEntries, connectionLogToLogEntries, honeypotToLogEntries, encodeToLogEntries } from '@/logs/adapters'
import type { TranslateFn } from '@/logs/adapters'
import { listAudit, getConnectionLog, listHoneypot, listBaitaiJobs, moveBlockToAllow } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { toErrorMessage } from '@/utils/error'

const { t } = useI18n()
const router = useRouter()

// vue-i18n's `t` carries many overloads; narrow it to the shape the pure
// adapters accept (TranslateFn) so threading it in stays type-clean.
const tr: TranslateFn = (key, named) => (named ? t(key, named) : t(key))

// ── Load: four independent sources merged into one list ─────────────────────
// Each source is caught individually so a single dead endpoint degrades to
// an empty slice instead of blanking the whole page — Promise.all would
// otherwise reject as soon as any one of the four rejects.

const allEntries = ref<LogEntry[]>([])
const error = ref('')

const { loading } = usePageLoad(async () => {
  const [audit, firewall, honeypot, encode] = await Promise.all([
    listAudit(500, 0).then(auditToLogEntries).catch(() => []),
    getConnectionLog(1, 500).then(r => connectionLogToLogEntries(r, tr)).catch(() => []),
    listHoneypot(500).then(r => honeypotToLogEntries(r, tr)).catch(() => []),
    listBaitaiJobs(500).then(r => encodeToLogEntries(r, tr)).catch(() => []),
  ])
  allEntries.value = [...audit, ...firewall, ...honeypot, ...encode]
}, error)

// ── Filters ───────────────────────────────────────────────────────────────

const DAY_MS = 86_400_000

const severities = ref<string[]>([])
const categories = ref<string[]>([])
const timeWindow = ref('7')
const search = ref('')

const severityOptions = computed(() => [
  { value: 'info', label: t('pages.logsPage.severityInfo') },
  { value: 'notice', label: t('pages.logsPage.severityNotice') },
  { value: 'warning', label: t('pages.logsPage.severityWarning') },
  { value: 'error', label: t('pages.logsPage.severityError') },
])

const categoryOptions = computed(() =>
  LOG_CATEGORIES.map(c => ({ value: c.key, label: t(categoryLabelKey(c.key)), icon: c.icon })),
)

const timeWindowOptions = computed(() => [
  { value: '1', label: t('pages.logsPage.window1d') },
  { value: '7', label: t('pages.logsPage.window7d') },
  { value: '30', label: t('pages.logsPage.window30d') },
  { value: '90', label: t('pages.logsPage.window90d') },
])

const filtered = computed<LogEntry[]>(() => {
  const sevs = severities.value
  const cats = categories.value
  const windowDays = parseInt(timeWindow.value, 10) || 7
  const cutoff = Date.now() - windowDays * DAY_MS
  const q = search.value.trim().toLowerCase()

  return allEntries.value
    .filter(e =>
      (sevs.length === 0 || sevs.includes(e.severity)) &&
      (cats.length === 0 || cats.includes(e.category)) &&
      e.at >= cutoff &&
      (q === '' || e.actor.toLowerCase().includes(q) || e.summary.toLowerCase().includes(q)),
    )
    .sort((a, b) => b.at - a.at)
})

// ── Count strip — per-category totals over the UNFILTERED set, so the strip
// stays a stable landmark while the filter bar narrows the feed below it.
// Doubles as a quick category filter (click a tile == toggle it in `categories`).

interface CategoryTotals { total: number; errors: number }

const categoryCounts = computed(() => {
  const map = new Map<LogCategory, CategoryTotals>(LOG_CATEGORIES.map(c => [c.key, { total: 0, errors: 0 }]))
  for (const e of allEntries.value) {
    const c = map.get(e.category)!
    c.total++
    if (e.severity === 'error') c.errors++
  }
  return map
})

function toggleCategory(key: LogCategory) {
  categories.value = categories.value.includes(key)
    ? categories.value.filter(c => c !== key)
    : [...categories.value, key]
}

function clearCategoryFilter() {
  categories.value = []
}

// ── Actions ───────────────────────────────────────────────────────────────

const actionError = ref('')

async function onAction({ action, entry }: { action: LogAction; entry: LogEntry }) {
  actionError.value = ''
  if (action.type === 'move-to-allowlist') {
    try {
      await moveBlockToAllow(action.ip)
      // Optimistic drop — the row just left the blocklist, no need to
      // re-fetch all four sources for one row's departure.
      allEntries.value = allEntries.value.filter(e => e.id !== entry.id)
    } catch (e: unknown) {
      actionError.value = toErrorMessage(e, 'Failed to move to allowlist')
    }
  } else if (action.type === 'link') {
    router.push(action.to)
  }
}
</script>

<template>
  <PageHeader
    :title="t('pages.logsPage.title')"
    :count="t('pages.logsPage.count', { n: allEntries.length })"
  />

  <div class="flex-1 overflow-y-auto p-8">
    <LoadingPlaceholder v-if="loading" :text="t('pages.logsPage.loading')" />
    <ErrorBanner v-else-if="error" :message="error" @dismiss="error = ''" />

    <template v-else>
      <ErrorBanner v-if="actionError" data-testid="logs-action-error" :message="actionError" @dismiss="actionError = ''" />

      <!-- Count strip: per-category totals, doubles as a quick category filter -->
      <div class="grid grid-cols-5 gap-2 mb-4">
        <button
          type="button"
          data-testid="count-tile-all"
          class="rounded-lg p-3 text-left transition-colors cursor-pointer border-none ring-1 focus:outline-none focus-visible:ring-2 focus-visible:ring-admin-accent"
          :class="categories.length === 0 ? 'bg-admin-accent-soft ring-admin-accent' : 'bg-admin-surface ring-admin-border hover:ring-admin-muted'"
          @click="clearCategoryFilter"
        >
          <div class="text-[10px] uppercase tracking-wide font-semibold text-admin-muted">{{ t('pages.logsPage.allCategories') }}</div>
          <div class="text-xl font-bold text-admin-fg mt-0.5">{{ allEntries.length.toLocaleString() }}</div>
        </button>

        <button
          v-for="cat in LOG_CATEGORIES"
          :key="cat.key"
          type="button"
          :data-testid="`count-tile-${cat.key}`"
          class="rounded-lg p-3 text-left transition-colors cursor-pointer border-none ring-1 focus:outline-none focus-visible:ring-2 focus-visible:ring-admin-accent"
          :class="categories.includes(cat.key) ? 'bg-admin-accent-soft ring-admin-accent' : 'bg-admin-surface ring-admin-border hover:ring-admin-muted'"
          @click="toggleCategory(cat.key)"
        >
          <div class="text-[10px] uppercase tracking-wide font-semibold text-admin-muted flex items-center gap-1">
            <span :class="cat.icon" class="text-xs" />{{ t(categoryLabelKey(cat.key)) }}
          </div>
          <div class="text-xl font-bold text-admin-fg mt-0.5">
            {{ categoryCounts.get(cat.key)?.total ?? 0 }}
            <span v-if="(categoryCounts.get(cat.key)?.errors ?? 0) > 0" class="text-xs font-semibold text-admin-danger ml-1">
              {{ t('pages.logsPage.errorCount', { n: categoryCounts.get(cat.key)!.errors }) }}
            </span>
          </div>
        </button>
      </div>

      <!-- Filter bar: one MultiSelect per multi-valued dimension, one OptionSelect for the single-valued time window -->
      <div class="flex items-center gap-2 flex-wrap bg-admin-surface border border-admin-border rounded-lg p-2.5 mb-4">
        <span class="text-[11px] font-semibold text-admin-muted uppercase tracking-wide px-1">{{ t('pages.logsPage.filter') }}</span>
        <MultiSelect
          v-model="severities"
          :options="severityOptions"
          :placeholder="t('pages.logsPage.severity')"
          :all-label="t('pages.logsPage.allSeverities')"
        />
        <MultiSelect
          v-model="categories"
          :options="categoryOptions"
          :placeholder="t('pages.logsPage.category')"
          :all-label="t('pages.logsPage.allCategories')"
        />
        <OptionSelect
          v-model="timeWindow"
          :options="timeWindowOptions"
          :clearable="false"
          :placeholder="t('pages.logsPage.timeWindow')"
        />
        <div class="relative flex-1 min-w-[180px]">
          <div class="i-carbon-search absolute left-2.5 top-1/2 -translate-y-1/2 text-admin-muted text-xs pointer-events-none" />
          <input
            v-model="search"
            type="text"
            data-testid="filter-search"
            class="input-base pl-7"
            :placeholder="t('pages.logsPage.searchPlaceholder')"
          >
        </div>
      </div>

      <LogFeed :entries="filtered" @action="onAction" />
    </template>
  </div>
</template>
