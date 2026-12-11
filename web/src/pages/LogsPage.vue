<script setup lang="ts">
/**
 * /admin/logs — merges the four independent log-ish feeds (audit trail,
 * firewall connection log, honeypot hits, encode queue) into one filterable
 * feed via the shared LogEntry model (see web/src/logs/logEntry.ts). This
 * page only fetches, merges, filters, and dispatches actions — all
 * source-specific mapping lives in web/src/logs/adapters.ts and all row
 * rendering lives in web/src/logs/LogFeed.vue.
 */
import { ref, computed, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import PageHeader from '@/components/ui/PageHeader.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import MultiSelect from '@/components/ui/MultiSelect.vue'
import OptionSelect from '@/components/ui/OptionSelect.vue'
import TabBar from '@/components/ui/TabBar.vue'
import DataTableToolbar from '@/components/ui/DataTableToolbar.vue'
import LogFeed from '@/logs/LogFeed.vue'
import { LOG_CATEGORIES, categoryLabelKey } from '@/logs/logEntry'
import type { LogEntry, LogAction } from '@/logs/logEntry'
import { auditToLogEntries, connectionLogToLogEntries, honeypotToLogEntries, encodeToLogEntries } from '@/logs/adapters'
import type { TranslateFn } from '@/logs/adapters'
import { listAudit, getConnectionLog, listHoneypot, listBaitaiJobs, moveBlockToAllow, unblockHoneypot } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { toErrorMessage } from '@/utils/error'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()

// vue-i18n's `t` carries many overloads; narrow it to the shape the pure
// adapters accept (TranslateFn) so threading it in stays type-clean.
const tr: TranslateFn = (key, named) => (named ? t(key, named) : t(key))

// ── Load: four independent sources merged into one list ─────────────────────
// Each source is caught individually so one dead endpoint does not blank the
// whole page. Honeypot failure is retained separately because that source has
// a user-facing retry workflow; the other feeds keep their existing behavior.

const auditEntries = ref<LogEntry[]>([])
const firewallEntries = ref<LogEntry[]>([])
const honeypotEntries = ref<LogEntry[]>([])
const encodeEntries = ref<LogEntry[]>([])
const allEntries = computed(() => [
  ...auditEntries.value,
  ...firewallEntries.value,
  ...honeypotEntries.value,
  ...encodeEntries.value,
])
const error = ref('')
const honeypotError = ref('')
const honeypotLoading = ref(false)

async function loadHoneypot(): Promise<void> {
  honeypotLoading.value = true
  try {
    const response = await listHoneypot(500)
    honeypotEntries.value = honeypotToLogEntries(response, tr)
    honeypotError.value = ''
  } catch (e: unknown) {
    const prefix = t('pages.logsPage.honeypotLoadFailed')
    const detail = toErrorMessage(e, '')
    honeypotError.value = detail ? `${prefix} ${detail}` : prefix
  } finally {
    honeypotLoading.value = false
  }
}

const { loading } = usePageLoad(async () => {
  await Promise.all([
    listAudit(500, 0).then(entries => { auditEntries.value = auditToLogEntries(entries, tr) }).catch(() => {}),
    getConnectionLog(1, 500).then(response => { firewallEntries.value = connectionLogToLogEntries(response, tr) }).catch(() => {}),
    loadHoneypot(),
    listBaitaiJobs(500).then(response => { encodeEntries.value = encodeToLogEntries(response, tr) }).catch(() => {}),
  ])
}, error)

// ── Filters ───────────────────────────────────────────────────────────────

const DAY_MS = 86_400_000

const severities = ref<string[]>([])
const categoryKeys = new Set<string>(LOG_CATEGORIES.map(category => category.key))

/** Category in `?category=`, or '' for all. An older link may name several
 *  categories ("audit,firewall"); one category shows at a time, so the
 *  first valid one wins. */
function categoryFromQuery(value: unknown): string {
  const raw = Array.isArray(value) ? value : [value]
  return raw
    .flatMap(item => typeof item === 'string' ? item.split(',') : [])
    .find(category => categoryKeys.has(category)) ?? ''
}

const category = ref<string>(categoryFromQuery(route.query.category))
// Honeypot hits are kept for 30 days, so a link straight to them opens the
// whole retention window.
const defaultTimeWindow = category.value === 'honeypot' ? '30' : '7'
const timeWindow = ref(defaultTimeWindow)
const search = ref(typeof route.query.search === 'string' ? route.query.search : '')

watch(() => route.query.search, value => {
  search.value = typeof value === 'string' ? value : ''
})

watch(() => route.query.category, (value) => {
  const next = categoryFromQuery(value)
  if (category.value !== next) category.value = next
})

watch(category, (next) => {
  if (route.query.category === (next || undefined)) return
  void router.replace({
    query: {
      ...route.query,
      category: next || undefined,
    },
  })
})

const severityOptions = computed(() => [
  { value: 'info', label: t('pages.logsPage.severityInfo') },
  { value: 'notice', label: t('pages.logsPage.severityNotice') },
  { value: 'warning', label: t('pages.logsPage.severityWarning') },
  { value: 'error', label: t('pages.logsPage.severityError') },
])

const timeWindowOptions = computed(() => [
  { value: '1', label: t('pages.logsPage.window1d') },
  { value: '7', label: t('pages.logsPage.window7d') },
  { value: '30', label: t('pages.logsPage.window30d') },
  { value: '90', label: t('pages.logsPage.window90d') },
])

const activeFilterCount = computed(() => (severities.value.length > 0 ? 1 : 0) + (timeWindow.value !== defaultTimeWindow ? 1 : 0))

function matchesSearch(entry: LogEntry, q: string): boolean {
  return entry.actor.toLowerCase().includes(q) ||
    entry.summary.toLowerCase().includes(q) ||
    entry.searchText.toLowerCase().includes(q) ||
    entry.detail.some(field => `${field.label} ${field.value}`.toLowerCase().includes(q))
}

const filtered = computed<LogEntry[]>(() => {
  const sevs = severities.value
  const cat = category.value
  const windowDays = parseInt(timeWindow.value, 10) || 7
  const cutoff = Date.now() - windowDays * DAY_MS
  const q = search.value.trim().toLowerCase()

  return allEntries.value
    .filter(e =>
      (sevs.length === 0 || sevs.includes(e.severity)) &&
      (cat === '' || e.category === cat) &&
      e.at >= cutoff &&
      (q === '' || matchesSearch(e, q)),
    )
    .sort((a, b) => b.at - a.at)
})

// ── Category tabs: per-category totals over the UNFILTERED set, so the
// counts stay stable while severity, time window and search narrow the feed.

const categoryTabs = computed(() => {
  const counts = new Map<string, number>()
  for (const e of allEntries.value) counts.set(e.category, (counts.get(e.category) ?? 0) + 1)
  return [
    { id: 'all', label: t('pages.logsPage.allCategories'), count: allEntries.value.length, testId: 'logs-tab-all' },
    ...LOG_CATEGORIES.map(c => ({
      id: c.key,
      label: t(categoryLabelKey(c.key)),
      count: counts.get(c.key) ?? 0,
      testId: `logs-tab-${c.key}`,
    })),
  ]
})

const selectedTab = computed(() => category.value || 'all')

function selectCategory(id: string) {
  category.value = id === 'all' ? '' : id
}

// ── Actions ───────────────────────────────────────────────────────────────

const actionError = ref('')
const pendingHoneypotIps = ref(new Set<string>())
const pendingEntryIds = computed(() => [...pendingHoneypotIps.value].map(ip => `honeypot:${ip}`))

function setHoneypotPending(ip: string, pending: boolean) {
  const next = new Set(pendingHoneypotIps.value)
  if (pending) next.add(ip)
  else next.delete(ip)
  pendingHoneypotIps.value = next
}

async function onAction({ action, entry }: { action: LogAction; entry: LogEntry }) {
  if (action.type === 'unblock-honeypot' && pendingHoneypotIps.value.has(action.ip)) return
  actionError.value = ''
  if (action.type === 'move-to-allowlist') {
    try {
      await moveBlockToAllow(action.ip)
      // Optimistic drop — the row just left the blocklist, no need to
      // re-fetch all four sources for one row's departure.
      firewallEntries.value = firewallEntries.value.filter(e => e.id !== entry.id)
    } catch (e: unknown) {
      actionError.value = toErrorMessage(e, 'Could not move to allowlist. Try again.')
    }
  } else if (action.type === 'unblock-honeypot') {
    setHoneypotPending(action.ip, true)
    try {
      await unblockHoneypot(action.ip)
      await loadHoneypot()
    } catch (e: unknown) {
      actionError.value = toErrorMessage(e, 'Could not unblock honeypot IP. Try again.')
    } finally {
      setHoneypotPending(action.ip, false)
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

  <div data-testid="logs-content" class="flex-1 overflow-y-auto p-4 sm:p-8">
    <LoadingPlaceholder v-if="loading" :text="t('pages.logsPage.loading')" />
    <ErrorBanner v-else-if="error" :message="error" @dismiss="error = ''" />

    <template v-else>
      <ErrorBanner v-if="actionError" data-testid="logs-action-error" :message="actionError" @dismiss="actionError = ''" />

      <div v-if="honeypotError" data-testid="honeypot-load-error" class="mb-4">
        <ErrorBanner :message="honeypotError" :dismissible="false" />
        <button
          type="button"
          data-testid="honeypot-retry"
          class="btn-secondary text-xs"
          :disabled="honeypotLoading"
          @click="loadHoneypot"
        >{{ t('settings.row.retry') }}</button>
      </div>

      <div
        v-if="honeypotLoading"
        data-testid="honeypot-loading"
        role="status"
        class="mb-4 flex items-center gap-2 text-sm text-admin-muted"
      >
        <span class="i-carbon-renew animate-spin" aria-hidden="true" />
        {{ t('pages.logsPage.loadingHoneypot') }}
      </div>

      <TabBar
        class="mb-4"
        :model-value="selectedTab"
        :tabs="categoryTabs"
        :label="t('pages.logsPage.category')"
        @update:model-value="selectCategory"
      />

      <LogFeed :entries="filtered" :pending-entry-ids="pendingEntryIds" @action="onAction">
        <template #toolbar>
          <DataTableToolbar
            v-model:search="search"
            :active-filter-count="activeFilterCount"
            :placeholder="t('pages.logsPage.searchPlaceholder')"
            :expanded-placeholder="t('pages.logsPage.searchPlaceholder')"
            search-test-id="filter-search"
          >
            <template #filters>
              <MultiSelect
                v-model="severities"
                :options="severityOptions"
                :placeholder="t('pages.logsPage.severity')"
                :all-label="t('pages.logsPage.allSeverities')"
              />
              <OptionSelect
                v-model="timeWindow"
                :options="timeWindowOptions"
                :clearable="false"
                :placeholder="t('pages.logsPage.timeWindow')"
                :aria-label="t('pages.logsPage.timeWindow')"
              />
            </template>
          </DataTableToolbar>
        </template>
      </LogFeed>
    </template>
  </div>
</template>
