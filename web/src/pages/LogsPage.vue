<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import PageHeader from '@/components/ui/PageHeader.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import MultiSelect from '@/components/ui/MultiSelect.vue'
import OptionSelect from '@/components/ui/OptionSelect.vue'
import TabBar from '@/components/ui/TabBar.vue'
import DataTableToolbar from '@/components/ui/DataTableToolbar.vue'
import ListPagination from '@/components/ui/ListPagination.vue'
import LogFeed from '@/logs/LogFeed.vue'
import { LOG_CATEGORIES, categoryLabelKey } from '@/logs/logEntry'
import type { LogEntry, LogAction } from '@/logs/logEntry'
import { logRowsToLogEntries, type TranslateFn } from '@/logs/adapters'
import { moveBlockToAllow, unblockHoneypot } from '@/api/client'
import { listLogs, type LogCategoryName, type LogDays, type LogSeverityName, type LogsParams, type LogsResponse } from '@/api/logs'
import { toErrorMessage } from '@/utils/error'

const PAGE_SIZE = 50
const DELAY_MS = 300

interface KeptPage {
  request: LogsParams
  entries: LogEntry[]
  nextCursor: string | null
}

interface PageRequest {
  index: number
  params: LogsParams
  mode: 'open' | 'filter' | 'next' | 'refresh'
}

const { t, locale } = useI18n()
const route = useRoute()
const router = useRouter()
const tr: TranslateFn = (key, named) => named ? t(key, named) : t(key)
const formatter = computed(() => new Intl.NumberFormat(locale.value))

function categoryFromQuery(value: unknown): LogCategoryName | undefined {
  return (Array.isArray(value) ? value : [value])
    .flatMap(item => typeof item === 'string' ? item.split(',') : [])
    .map(name => LOG_CATEGORIES.find(category => category.key === name)?.key)
    .find(category => category !== undefined)
}

const category = computed(() => categoryFromQuery(route.query.category))
const defaultTimeWindow = category.value === 'honeypot' ? '30' : '7'
const timeWindow = ref(defaultTimeWindow)
const severities = ref<string[]>([])
const order = ref<LogsParams['order']>('desc')
const search = ref(typeof route.query.search === 'string' ? route.query.search : '')
const debouncedSearch = ref(search.value.trim())
let searchTimer: ReturnType<typeof setTimeout> | undefined

watch(() => route.query.search, value => {
  clearTimeout(searchTimer)
  search.value = typeof value === 'string' ? value : ''
  debouncedSearch.value = search.value.trim()
})

watch(search, value => {
  clearTimeout(searchTimer)
  const query = value.trim()
  if (query !== debouncedSearch.value) {
    searchTimer = setTimeout(() => { debouncedSearch.value = query }, DELAY_MS)
  }
})

const severityOptions = computed<{ value: LogSeverityName; label: string }[]>(() => [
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

const activeFilterCount = computed(() => Number(severities.value.length > 0) + Number(timeWindow.value !== defaultTimeWindow))
const filters = computed<LogsParams>(() => {
  const params: LogsParams = { days: Number(timeWindow.value) as LogDays, order: order.value }
  if (category.value) params.category = category.value
  if (severities.value.length) params.severities = severities.value as LogSeverityName[]
  if (debouncedSearch.value) params.q = debouncedSearch.value
  return params
})

const content = ref<HTMLElement>()
const pages = shallowRef<KeptPage[]>([])
const pageIndex = ref(0)
const shown = computed(() => pages.value[pageIndex.value])
const totals = ref<LogsResponse['totals']>(null)
const failedSources = ref<Partial<Record<LogCategoryName, string>>>({})

function storedCount(key: LogCategoryName) {
  return key in failedSources.value ? undefined : totals.value?.[key]
}

// True from a deletion until counts read after it arrive.
let areCountsOutdated = false

// A source can take seconds to fail again, so only a list that shows its entries asks for its count.
function needsCounts() {
  return totals.value == null || areCountsOutdated
    || LOG_CATEGORIES.some(({ key }) => (!category.value || category.value === key) && storedCount(key) == null)
}

const hasFailedSource = computed(() => Object.keys(failedSources.value).length > 0)
const storedTotal = computed(() => {
  const counts = LOG_CATEGORIES.map(({ key }) => storedCount(key)).filter((count): count is number => count != null)
  return counts.length ? counts.reduce((sum, count) => sum + count, 0) : undefined
})
const matchedTotal = ref(0)
const barTotal = ref(0)
const encodeNewestOnly = ref(false)
let latestList: string | undefined

const categoryTabs = computed(() => [
  { id: 'all', label: t('pages.logsPage.allCategories'), count: storedTotal.value == null ? undefined : formatter.value.format(storedTotal.value), testId: 'logs-tab-all' },
  ...LOG_CATEGORIES.map(({ key }) => {
    const count = storedCount(key)
    return {
      id: key,
      label: t(categoryLabelKey(key)),
      count: count == null ? undefined : formatter.value.format(count),
      testId: 'logs-tab-' + key,
    }
  }),
])

function selectCategory(id: string) {
  void router.replace({ query: { ...route.query, category: id === 'all' ? undefined : id } })
}

const pending = shallowRef<PageRequest>()
const busy = ref(false)
const pageError = shallowRef<{ operation: PageRequest; detail: string }>()
let currentRead: AbortController | undefined

onBeforeUnmount(() => {
  clearTimeout(searchTimer)
  currentRead?.abort()
  pages.value = []
})

function showPage(index: number) {
  pageIndex.value = index
  void nextTick(() => content.value?.firstElementChild?.scrollIntoView?.({ block: 'start' }))
}

async function loadPage(operation: PageRequest) {
  currentRead?.abort()
  const read = new AbortController()
  currentRead = read
  pending.value = operation
  pageError.value = undefined
  busy.value = false
  const timer = setTimeout(() => {
    if (currentRead === read) busy.value = true
  }, DELAY_MS)

  const { index, params, mode } = operation
  try {
    const { signal } = read
    // The server counts only when a request has no cursor.
    const counted = params.totals && params.cursor
      ? await listLogs({ ...params, cursor: undefined }, signal)
      : undefined
    if (signal.aborted) return
    const response = await listLogs(counted ? { ...params, list: counted.list, totals: undefined } : params, signal)
    if (signal.aborted) return
    // Keep skips reported on later pages when navigating back or replaying a start cursor.
    latestList = response.list
    encodeNewestOnly.value = response.encode_newest_only
    for (const answer of counted ? [counted, response] : [response]) {
      if (answer.totals != null) {
        totals.value = answer.totals
        areCountsOutdated = false
      }
      if (answer.total != null) matchedTotal.value = answer.total
      for (const { category, error } of answer.failed) failedSources.value[category] = error
    }

    if (index > 0 && response.entries.length === 0) {
      pages.value = pages.value.slice(0, index)
      barTotal.value = index * PAGE_SIZE
      if (mode === 'refresh') showPage(index - 1)
      return
    }

    const pageParams = { ...params }
    delete pageParams.list
    delete pageParams.totals
    const page = {
      request: mode === 'refresh' ? pages.value[index]?.request ?? pageParams : pageParams,
      entries: logRowsToLogEntries(response.entries, tr),
      nextCursor: response.next_cursor ?? null,
    }
    pages.value = [...pages.value.slice(0, index), page]
    barTotal.value = page.nextCursor && response.entries.length === PAGE_SIZE
      ? matchedTotal.value
      : index * PAGE_SIZE + response.entries.length
    if (index !== pageIndex.value) showPage(index)
  } catch (error: unknown) {
    if (!read.signal.aborted) pageError.value = { operation, detail: toErrorMessage(error, '') }
  } finally {
    clearTimeout(timer)
    if (currentRead === read) {
      currentRead = undefined
      pending.value = undefined
      busy.value = false
    }
  }
}

function openList(withTotals: boolean, mode: 'open' | 'filter' = 'open') {
  pages.value = []
  pageIndex.value = 0
  matchedTotal.value = 0
  barTotal.value = 0
  failedSources.value = {}
  latestList = undefined
  const params = withTotals ? { ...filters.value, totals: true } : filters.value
  void loadPage({ index: 0, params, mode })
}

watch(filters, (_, previous) => openList(needsCounts(), previous === undefined ? 'open' : 'filter'), { immediate: true })

function goToPage(page: number) {
  if (pending.value) return
  const index = page - 1
  if (pages.value[index]) {
    pageError.value = undefined
    showPage(index)
    return
  }
  const current = shown.value
  if (index === pageIndex.value + 1 && current?.nextCursor && latestList) {
    const params = { ...current.request, list: latestList, cursor: current.nextCursor }
    void loadPage({ index, params, mode: 'next' })
  }
}

function withCounts(operation: PageRequest): PageRequest {
  return { ...operation, params: { ...operation.params, totals: true } }
}

function retryPage() {
  if (!pageError.value || pending.value) return
  const { operation } = pageError.value
  void loadPage(areCountsOutdated ? withCounts(operation) : operation)
}

const actionError = ref('')
const pendingHoneypotIps = ref(new Set<string>())
const pendingEntryIds = computed(() => [...pendingHoneypotIps.value].map(ip => 'honeypot:' + ip))

function removeCachedEntry(id: string) {
  pages.value = pages.value.map(page => page.entries.some(row => row.id === id)
    ? { ...page, entries: page.entries.filter(row => row.id !== id) }
    : page)
}

function refreshWithCounts(index: number) {
  const params = { ...pages.value[index]!.request, list: latestList, totals: true }
  return loadPage({ index, params, mode: 'refresh' })
}

async function onAction({ action, entry }: { action: LogAction; entry: LogEntry }) {
  if (action.type === 'unblock-honeypot' && pendingHoneypotIps.value.has(action.ip)) return
  actionError.value = ''
  if (action.type === 'move-to-allowlist') {
    try {
      await moveBlockToAllow(action.ip)
      removeCachedEntry(entry.id)
    } catch (error: unknown) {
      actionError.value = toErrorMessage(error, 'Could not move to allowlist. Try again.')
    }
  } else if (action.type === 'unblock-honeypot') {
    const page = shown.value
    if (!page) return
    pendingHoneypotIps.value.add(action.ip)
    try {
      await unblockHoneypot(action.ip)
      areCountsOutdated = true
      removeCachedEntry(entry.id)
      const index = pages.value.findIndex(cached => cached.request === page.request)
      if (index >= 0) await refreshWithCounts(index)
      // A request already in flight may have read the hit before deletion.
      else if (pending.value) await loadPage(withCounts(pending.value))
      else if (shown.value) await refreshWithCounts(pageIndex.value)
    } catch (error: unknown) {
      actionError.value = toErrorMessage(error, 'Could not unblock honeypot IP. Try again.')
    } finally {
      pendingHoneypotIps.value.delete(action.ip)
    }
  } else {
    void router.push(action.to)
  }
}
</script>

<template>
  <PageHeader
    :title="t('pages.logsPage.title')"
    :count="storedTotal == null ? undefined : t('pages.logsPage.count', { n: formatter.format(storedTotal) }, storedTotal)"
  />

  <div ref="content" data-testid="logs-content" class="flex-1 overflow-y-auto p-4 sm:p-8">
    <LoadingPlaceholder v-if="pending?.mode === 'open'" :text="t('pages.logsPage.loading')" />

    <template v-else>
      <ErrorBanner v-if="actionError" data-testid="logs-action-error" :message="actionError" @dismiss="actionError = ''" />

      <TabBar
        class="mb-4"
        :model-value="category ?? 'all'"
        :tabs="categoryTabs"
        :label="t('pages.logsPage.category')"
        @update:model-value="selectCategory"
      />

      <ErrorBanner
        v-for="(error, source) in failedSources"
        :key="source"
        :data-testid="'logs-source-failed-' + source"
        :message="t('pages.logsPage.sourceFailed.' + source) + ' ' + error"
        :dismissible="false"
        class="flex-wrap"
      >
        <button type="button" class="btn-secondary ml-auto text-xs" :data-testid="'logs-source-retry-' + source" @click="openList(true)">
          {{ t('settings.row.retry') }}
        </button>
      </ErrorBanner>

      <p v-if="encodeNewestOnly && (category === undefined || category === 'encode')" data-testid="logs-encode-newest-only" class="mb-4 text-sm text-admin-muted">
        {{ t('pages.logsPage.encodeNewestOnly') }}
      </p>

      <LogFeed
        :entries="shown?.entries ?? []"
        :pending-entry-ids="pendingEntryIds"
        :order="order"
        :empty-text="(storedTotal ?? 0) > 0 ? t('pages.logsPage.emptyFiltered') : undefined"
        @action="onAction"
        @update:order="order = $event"
      >
        <template v-if="!shown || (!storedTotal && hasFailedSource)" #empty>
          <LoadingPlaceholder v-if="pending" role="status" :text="t('pages.logsPage.loading')" />
        </template>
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

      <ErrorBanner
        v-if="pageError"
        data-testid="logs-page-error"
        :message="[t('pages.logsPage.pageLoadFailed', { page: pageError.operation.index + 1 }), pageError.detail].filter(Boolean).join(' ')"
        :dismissible="false"
        class="mt-3 flex-wrap"
      >
        <button type="button" class="btn-secondary ml-auto text-xs" data-testid="logs-page-retry" @click="retryPage">
          {{ t('settings.row.retry') }}
        </button>
      </ErrorBanner>

      <ListPagination
        v-if="barTotal > PAGE_SIZE"
        class="mt-3"
        :page="pageIndex + 1"
        :page-size="PAGE_SIZE"
        :total="barTotal"
        :label="t('pages.logsPage.entriesLabel')"
        :busy="busy"
        :busy-label="pending ? t('pages.logsPage.loadingPage', { page: pending.index + 1 }) : undefined"
        @update:page="goToPage"
      />
    </template>
  </div>
</template>
