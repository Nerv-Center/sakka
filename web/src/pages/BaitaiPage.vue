<script setup lang="ts">
import { ref, computed, onMounted, onUnmounted, watch, nextTick } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import PageHeader from '@/components/ui/PageHeader.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import Badge from '@/components/ui/Badge.vue'
import DataTable from '@/components/ui/DataTable.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import EncodingJobProgress from '@/components/encoding/EncodingJobProgress.vue'
import { useTableSort, type ColumnDef } from '@/composables/useDataTable'
import { useBaitaiQueue } from '@/composables/useBaitaiQueue'
import { retryBaitaiJob, cancelBaitaiJob } from '@/api/client'
import type { BaitaiJobView, BaitaiErrorLogEntry } from '@/api/types'
import EncodingPresets from '@/components/encoding/EncodingPresets.vue'
import { editableParams, encodingLabel } from '@/encoding/recipe'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const activeTab = computed<'jobs' | 'presets'>(() => route.query.tab === 'presets' ? 'presets' : 'jobs')
const mediaFilter = computed(() => typeof route.query.media === 'string' ? route.query.media : '')

function setTab(tab: 'jobs' | 'presets') {
  void router.replace({
    query: { ...route.query, tab: tab === 'presets' ? 'presets' : undefined },
  })
}

function clearMediaFilter() {
  void router.replace({ query: { ...route.query, media: undefined } })
}

// ── Live queue composable ──────────────────────────────────────────────────

const {
  jobs,
  encoderOnline,
  loading,
  error,
  connected,
  refreshing,
  stale,
  lastSyncedAt,
  elapsedByJobId,
  refresh,
  initialLoad,
} = useBaitaiQueue()

onMounted(() => { void initialLoad() })

async function handleRefresh() {
  await refresh()
}

// ── Filters ─────────────────────────────────────────────────────────────────

type StatusFilter = 'all' | 'pending' | 'processing' | 'done' | 'failed' | 'canceled'
type KindFilter = 'all' | 'image' | 'video' | 'blender'

const statusFilter = ref<StatusFilter>('all')
const kindFilter = ref<KindFilter>('all')

const scopedJobs = computed(() => jobs.value.filter(j => {
  const matchKind = kindFilter.value === 'all' ||
    (kindFilter.value === 'image' ? j.kind === 'avif' || j.kind === 'jxl' : j.kind === kindFilter.value)
  return matchKind && (!mediaFilter.value || j.media_filename === mediaFilter.value)
}))
const counts = computed(() => ({
  all: scopedJobs.value.length,
  pending: scopedJobs.value.filter(j => j.status === 'pending').length,
  processing: scopedJobs.value.filter(j => j.status === 'processing').length,
  done: scopedJobs.value.filter(j => j.status === 'done').length,
  failed: scopedJobs.value.filter(j => j.status === 'failed').length,
  canceled: scopedJobs.value.filter(j => j.status === 'canceled').length,
}))
const filteredJobs = computed(() => scopedJobs.value.filter(j => statusFilter.value === 'all' || j.status === statusFilter.value))
const { sort, sorted, toggleSort } = useTableSort(filteredJobs, { column: 'created_at', direction: 'desc' })
const columns = computed<ColumnDef[]>(() => [
  { key: 'media_filename', label: t('pages.baitaiPage.colFile') },
  { key: 'status', label: t('pages.baitaiPage.colStatus') },
  { key: 'progress', label: t('pages.baitaiPage.colProgress') },
  { key: 'created_at', label: t('pages.baitaiPage.colCreated') },
  { key: 'actions', label: '', sortable: false },
])
const kindOptions = computed(() => (['all', 'image', 'video', 'blender'] as const).map(k => ({
  slug: k, name: k === 'all' ? t('pages.baitaiPage.ux.allTypes') : kindFilterLabel(k),
})))
function setKind(value: string | string[]) {
  if (typeof value === 'string' && ['all', 'image', 'video', 'blender'].includes(value)) kindFilter.value = value as KindFilter
}
const hasFilters = computed(() => statusFilter.value !== 'all' || kindFilter.value !== 'all' || !!mediaFilter.value)
function clearFilters() { statusFilter.value = 'all'; kindFilter.value = 'all'; clearMediaFilter() }
const statusUnavailable = computed(() => stale.value || !!error.value || !lastSyncedAt.value)
const encoderLabel = computed(() => loading.value ? t('pages.baitaiPage.ux.checking') : statusUnavailable.value
  ? t('pages.baitaiPage.ux.statusUnavailable') : encoderOnline.value ? t('pages.baitaiPage.encoderOnline') : t('pages.baitaiPage.encoderOffline'))

// Match the available content width, including when Codex or the admin sidebar is open.
const contentEl = ref<HTMLElement | null>(null)
const contentWidth = ref(1280)
let resizeObserver: ResizeObserver | undefined
watch(contentEl, el => {
  resizeObserver?.disconnect()
  if (!el || typeof ResizeObserver === 'undefined') return
  resizeObserver = new ResizeObserver(entries => { contentWidth.value = entries[0]?.contentRect.width ?? 1280 })
  resizeObserver.observe(el)
}, { flush: 'post' })
onUnmounted(() => resizeObserver?.disconnect())

async function handleTabKey(event: KeyboardEvent) {
  if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) return
  event.preventDefault()
  const tab = event.key === 'Home' ? 'jobs' : event.key === 'End' ? 'presets' : activeTab.value === 'jobs' ? 'presets' : 'jobs'
  await router.replace({ query: { ...route.query, tab: tab === 'presets' ? 'presets' : undefined } })
  await nextTick()
  document.getElementById(`encoding-${tab}-tab`)?.focus()
}

// ── Detail panel ─────────────────────────────────────────────────────────────

const DOCK_KEY = 'baitai-panel-dock'
const dockPosition = ref<'bottom' | 'right'>(
  localStorage.getItem(DOCK_KEY) === 'right' ? 'right' : 'bottom',
)
function setDock(pos: 'bottom' | 'right') {
  dockPosition.value = pos
  localStorage.setItem(DOCK_KEY, pos)
}

const selectedJobId = ref<number | null>(null)
const selectedJob = computed(() => jobs.value.find(j => j.id === selectedJobId.value) ?? null)
const expanded = computed(() => new Set(selectedJob.value ? [String(selectedJob.value.id)] : []))
const sideDock = computed(() => dockPosition.value === 'right' && contentWidth.value >= 1100)
const tableLayout = computed(() => contentWidth.value - (sideDock.value && selectedJob.value ? 456 : 0) < 760 ? 'cards' : 'table')
watch([statusFilter, kindFilter, mediaFilter], () => { selectedJobId.value = null })

function selectJob(job: BaitaiJobView) {
  selectedJobId.value = selectedJob.value?.id === job.id ? null : job.id
}

// ── Preview toggle (persisted) ────────────────────────────────────────────────

const PREVIEW_KEY = 'baitai-preview-on'
const showPreview = ref(localStorage.getItem(PREVIEW_KEY) !== 'false')

function togglePreview() {
  showPreview.value = !showPreview.value
  localStorage.setItem(PREVIEW_KEY, String(showPreview.value))
  // Hide the video player when preview is turned off
  if (!showPreview.value) videoExpanded.value = false
}

/** Whether the user clicked "play" to expand the video player. */
const videoExpanded = ref(false)

function handlePreviewError(ev: Event) {
  const img = ev.target as HTMLImageElement
  img.style.display = 'none'
}

// When selection changes, reset video expanded state
let detailTrigger: HTMLElement | null = null
async function selectJobAndResetVideo(job: BaitaiJobView) {
  if (selectedJob.value?.id !== job.id) videoExpanded.value = false
  detailTrigger = contentEl.value?.querySelector(`[data-row-key="${job.id}"] .encoding-file`) ?? null
  selectJob(job)
  if (selectedJobId.value !== null) {
    await nextTick()
    const panel = document.getElementById('encoding-job-detail')
    panel?.focus({ preventScroll: true })
    panel?.scrollIntoView?.({ block: 'nearest' })
  }
}
function closeDetail() {
  selectedJobId.value = null
  detailTrigger?.focus()
}

// ── Media URL helpers ──────────────────────────────────────────────────────

/** Encode a media path for the `/media/{*filename}` wildcard route: encode each
 *  segment but keep the slashes as path separators (scoped files are `space/file`). */
function mediaPath(filename: string): string {
  return filename.split('/').map(encodeURIComponent).join('/')
}

/** URL for the primary media file — the original image or transcoded video. */
function mediaUrl(job: BaitaiJobView): string {
  return `/media/${mediaPath(job.media_filename)}`
}

/**
 * URL for the video poster thumbnail. Mirrors the backend's
 * `sakka_media::convert::video::thumbnail_path`: the poster sits next to the
 * source under `.variants/` as `<full-filename>.thumb.jpg`
 * (e.g. `films/clip.mp4` → `films/.variants/clip.mp4.thumb.jpg`;
 * flat `clip.mp4` → `.variants/clip.mp4.thumb.jpg`).
 * May 404 if not generated yet — the `onerror` handler hides the `<img>`.
 */
function videoPosterUrl(job: BaitaiJobView): string {
  const f = job.media_filename
  const slash = f.lastIndexOf('/')
  const name = slash >= 0 ? f.slice(slash + 1) : f
  const dir = slash >= 0 ? `${mediaPath(f.slice(0, slash))}/` : ''
  return `/media/${dir}.variants/${encodeURIComponent(name)}.thumb.jpg`
}

/** Preview source for image jobs (avif / jxl) — the original file. */
function imageSrc(job: BaitaiJobView): string {
  return mediaUrl(job)
}

// ── Retry ────────────────────────────────────────────────────────────────────

const retryError = ref('')
const retrying = ref(false)

async function handleRetry(job: BaitaiJobView) {
  retryError.value = ''
  retrying.value = true
  try {
    await retryBaitaiJob(job.id)
    await refresh()
  } catch (e: unknown) {
    retryError.value = e instanceof Error ? e.message : t('pages.baitaiPage.retryFailed')
  } finally {
    retrying.value = false
  }
}

// ── Cancel ────────────────────────────────────────────────────────────────────

const cancelError = ref('')
const canceling = ref(false)

async function handleCancel(job: BaitaiJobView) {
  cancelError.value = ''
  canceling.value = true
  try {
    await cancelBaitaiJob(job.id)
    await refresh()
  } catch (e: unknown) {
    cancelError.value = e instanceof Error ? e.message : t('pages.baitaiPage.cancelFailed')
  } finally {
    canceling.value = false
  }
}

// ── Value-driven label helpers (static keys for type-checker) ─────────────────

function statusFilterLabel(s: StatusFilter): string {
  switch (s) {
    case 'all':        return t('pages.baitaiPage.statusFilter.all')
    case 'pending':    return t('pages.baitaiPage.statusFilter.pending')
    case 'processing': return t('pages.baitaiPage.statusFilter.processing')
    case 'done':       return t('pages.baitaiPage.statusFilter.done')
    case 'failed':     return t('pages.baitaiPage.statusFilter.failed')
    case 'canceled':   return t('pages.baitaiPage.statusFilter.canceled')
  }
}

function kindFilterLabel(k: KindFilter): string {
  switch (k) {
    case 'all':     return t('pages.baitaiPage.kindFilter.all')
    case 'image':   return t('pages.baitaiPage.kindFilter.image')
    case 'video':   return t('pages.baitaiPage.kindFilter.video')
    case 'blender': return t('pages.baitaiPage.kindFilter.blender')
  }
}

// ── Formatting helpers ────────────────────────────────────────────────────────

function relativeTime(unixSecs: number): string {
  const diffMs = Date.now() - unixSecs * 1000
  const diffSec = Math.floor(diffMs / 1000)
  if (diffSec < 60) return t('pages.baitaiPage.secondsAgo', { n: diffSec })
  const diffMin = Math.floor(diffSec / 60)
  if (diffMin < 60) return t('pages.baitaiPage.minutesAgo', { n: diffMin })
  const diffH = Math.floor(diffMin / 60)
  if (diffH < 24) return t('pages.baitaiPage.hoursAgo', { n: diffH })
  const diffD = Math.floor(diffH / 24)
  return t('pages.baitaiPage.daysAgo', { n: diffD })
}

function formatTs(unixSecs: number | null | undefined): string {
  if (!unixSecs) return '—'
  return new Date(unixSecs * 1000).toLocaleString()
}

function statusVariant(status: string): string {
  switch (status) {
    case 'pending': return 'gray'
    case 'processing': return 'scheduled'
    case 'done': return 'published'
    case 'failed': return 'block'
    case 'canceled': return 'gray'
    default: return 'gray'
  }
}

function kindLabel(kind: string): string {
  switch (kind) {
    case 'avif': return 'AVIF'
    case 'jxl': return 'JXL'
    case 'video': return 'VIDEO'
    case 'blender': return 'BLENDER'
    default: return kind.toUpperCase()
  }
}

function lastErrorEntry(job: BaitaiJobView): BaitaiErrorLogEntry | null {
  if (!job.error_log || job.error_log.length === 0) return null
  return [...job.error_log].sort((a, b) => b.attempt - a.attempt)[0] ?? null
}

/** Format duration_secs as m:ss */
function formatDuration(secs: number): string {
  const m = Math.floor(secs / 60)
  const s = Math.floor(secs % 60)
  return `${m}:${s.toString().padStart(2, '0')}`
}

/** Format source_specs as a single readable line: "h264 * 1920x1080 * 29.97fps * 1:23" */
function sourceSpecsLine(job: BaitaiJobView): string | null {
  const s = job.source_specs
  if (!s) return null
  const fps = s.fps % 1 === 0 ? `${s.fps}fps` : `${s.fps.toFixed(2)}fps`
  return `${s.codec} · ${s.width}×${s.height} · ${fps} · ${formatDuration(s.duration_secs)}`
}

function visibleParams(job: BaitaiJobView): [string, unknown][] {
  return editableParams(job.params)
}

function manualEncodingLabel(job: BaitaiJobView): string | null {
  return encodingLabel(job.params)
}
</script>

<template>
  <PageHeader :title="t('pages.baitaiPage.title')" class="encoding-header">
    <template #actions>
      <div v-if="activeTab === 'jobs'" class="flex items-center gap-3 flex-wrap">
        <span class="inline-flex items-center gap-2 text-xs text-admin-muted" role="status"
          :title="t('pages.baitaiPage.ux.availabilityHint')">
          <span class="w-2 h-2 rounded-full" :class="!loading && !statusUnavailable && encoderOnline ? 'bg-admin-accent' : 'bg-admin-muted'" aria-hidden="true" />
          {{ encoderLabel }}
        </span>
        <button class="encoding-button" :title="t('pages.baitaiPage.refresh')" :aria-disabled="refreshing || loading" :aria-busy="refreshing" @click="!refreshing && !loading && handleRefresh()">
          <span class="i-carbon-renew text-base" aria-hidden="true" />
          {{ refreshing ? t('pages.baitaiPage.ux.refreshing') : t('pages.baitaiPage.refresh') }}
        </button>
      </div>
    </template>
  </PageHeader>

  <div class="encoding-tabs border-b border-admin-border bg-admin-surface">
    <div class="flex gap-5" role="tablist" aria-label="Encoding sections" @keydown="handleTabKey">
      <button v-for="tab in (['jobs', 'presets'] as const)" :id="`encoding-${tab}-tab`" :key="tab" :data-testid="`encoding-${tab}-tab`"
        class="pb-3 pt-4 text-sm font-semibold border-b-2 transition-colors"
        :class="activeTab === tab ? 'border-admin-accent text-admin-accent' : 'border-transparent text-admin-muted hover:text-admin-fg'"
        role="tab" :aria-selected="activeTab === tab" :tabindex="activeTab === tab ? 0 : -1" :aria-controls="`encoding-${tab}-panel`" @click="setTab(tab)">
        {{ tab === 'jobs' ? t('pages.baitaiPage.ux.jobs') : t('pages.baitaiPage.ux.presets') }}
      </button>
    </div>
  </div>

  <div v-if="activeTab === 'presets'" id="encoding-presets-panel" role="tabpanel" aria-labelledby="encoding-presets-tab" class="encoding-body flex-1 overflow-y-auto">
    <EncodingPresets />
  </div>
  <div v-else id="encoding-jobs-panel" role="tabpanel" aria-labelledby="encoding-jobs-tab" class="flex-1 overflow-y-auto min-h-0">
    <div ref="contentEl" class="encoding-body flex flex-col gap-4">
      <LoadingPlaceholder v-if="loading" :text="t('pages.baitaiPage.loadingQueue')" />
      <template v-else>
        <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />
        <p v-if="statusUnavailable && lastSyncedAt" class="text-sm text-admin-muted" role="status">{{ t('pages.baitaiPage.ux.stale') }}</p>
        <div v-if="!statusUnavailable && !encoderOnline" class="encoding-notice text-sm text-admin-muted">
          <span class="i-carbon-information text-base shrink-0" aria-hidden="true" />
          <p>{{ t('pages.baitaiPage.ux.offlineHelp') }}</p>
        </div>
        <p v-if="!connected && !statusUnavailable" class="text-xs text-admin-muted" role="status">{{ t('pages.baitaiPage.ux.reconnecting') }}</p>

        <EmptyState v-if="!lastSyncedAt" icon="i-carbon-warning-alt">{{ t('pages.baitaiPage.ux.loadFailed') }}</EmptyState>
        <EmptyState v-else-if="jobs.length === 0" icon="i-carbon-media-library" class="rounded-xl border border-admin-border bg-admin-surface px-5">
          <h2 class="text-base font-semibold text-admin-fg">{{ t('pages.baitaiPage.ux.emptyTitle') }}</h2>
          <p class="max-w-sm leading-relaxed">{{ t('pages.baitaiPage.ux.emptyHelp') }}</p>
          <RouterLink to="/admin/media" class="encoding-button mt-3 text-admin-accent">{{ t('pages.baitaiPage.ux.openMedia') }}</RouterLink>
        </EmptyState>
        <template v-else>
          <div v-if="mediaFilter" class="encoding-notice text-sm text-admin-fg">
            <span class="min-w-0 break-all">{{ t('pages.baitaiPage.ux.forMedia') }} <strong class="font-mono">{{ mediaFilter }}</strong></span>
            <button class="encoding-button ml-auto shrink-0" @click="clearMediaFilter">{{ t('pages.baitaiPage.ux.clear') }}</button>
          </div>
          <div class="flex items-center justify-between flex-wrap gap-3">
            <h2 class="text-sm font-semibold text-admin-fg">{{ t('pages.baitaiPage.ux.recentJobs') }}</h2>
            <div class="flex items-center flex-wrap gap-3">
              <button v-if="hasFilters" class="encoding-button" @click="clearFilters">{{ t('pages.baitaiPage.ux.clearFilters') }}</button>
              <SearchSelect :model-value="kindFilter" :options="kindOptions" :searchable="false" :clearable="false" :aria-label="t('pages.baitaiPage.ariaFilterByKind')" @update:model-value="setKind" />
            </div>
          </div>
          <div class="flex flex-wrap gap-1" role="group" :aria-label="t('pages.baitaiPage.ariaFilterByStatus')">
            <button v-for="s in (['all', 'pending', 'processing', 'done', 'failed', 'canceled'] as const)" :key="s"
              class="min-h-9 px-3 py-2 rounded-lg text-xs font-medium transition-colors flex items-center gap-2"
              :class="statusFilter === s ? 'bg-admin-accent-soft text-admin-accent' : 'text-admin-muted hover:bg-admin-hover hover:text-admin-fg'"
              :aria-pressed="statusFilter === s" @click="statusFilter = s">
              {{ statusFilterLabel(s) }} <span class="tabular-nums">{{ counts[s] }}</span>
            </button>
          </div>
          <p v-if="jobs.length === 100" class="text-xs text-admin-muted">{{ t('pages.baitaiPage.ux.recentLimit') }}</p>
          <ErrorBanner v-if="retryError" :message="retryError" @dismiss="retryError = ''" />
          <ErrorBanner v-if="cancelError" :message="cancelError" @dismiss="cancelError = ''" />

          <div class="encoding-workspace flex gap-4 min-w-0" :class="sideDock ? 'flex-row' : 'flex-col'">
            <div class="min-w-0 flex-1">
              <DataTable :rows="sorted" :columns="columns" :sort="sort" :layout="tableLayout" :expanded="expanded" :key-fn="j => String(j.id)" @sort="toggleSort" @toggle-expand="selectJobAndResetVideo">
                <template #row="{ row: job }">
                  <td class="px-4 py-3">
                    <button class="encoding-file font-mono text-xs text-admin-fg text-left break-all" :aria-expanded="selectedJobId === job.id" aria-controls="encoding-job-detail" @click.stop="selectJobAndResetVideo(job)">{{ job.media_filename }}</button>
                    <p class="mt-1 text-xs text-admin-muted">{{ kindLabel(job.kind) }}<span v-if="job.space"> · {{ job.space }}</span></p>
                  </td>
                  <td class="px-4 py-3"><Badge :variant="statusVariant(job.status)" size="xs" dot>{{ statusFilterLabel(job.status as StatusFilter) }}</Badge></td>
                  <td class="px-4 py-3"><EncodingJobProgress :job="job" :elapsed="elapsedByJobId.get(job.id)" /></td>
                  <td class="px-4 py-3 text-xs text-admin-muted whitespace-nowrap" :title="formatTs(job.created_at)">{{ relativeTime(job.created_at) }}</td>
                  <td class="px-4 py-3">
                    <button v-if="job.status === 'failed'" class="encoding-button" :disabled="retrying" @click.stop="handleRetry(job)">{{ t('pages.baitaiPage.retry') }}</button>
                    <button v-else-if="job.status === 'pending' || job.status === 'processing'" class="encoding-button" :disabled="canceling" @click.stop="handleCancel(job)">{{ t('pages.baitaiPage.cancel') }}</button>
                  </td>
                </template>
                <template #card="{ row: job }">
                  <div class="flex flex-col gap-3 min-w-0">
                    <div class="flex items-start justify-between gap-3">
                      <button class="encoding-file font-mono text-sm text-admin-fg text-left break-all min-w-0" :aria-expanded="selectedJobId === job.id" aria-controls="encoding-job-detail" @click.stop="selectJobAndResetVideo(job)">{{ job.media_filename }}</button>
                      <Badge :variant="statusVariant(job.status)" size="xs" dot>{{ statusFilterLabel(job.status as StatusFilter) }}</Badge>
                    </div>
                    <div class="flex justify-between gap-3 text-xs text-admin-muted"><span>{{ kindLabel(job.kind) }}</span><span :title="formatTs(job.created_at)">{{ relativeTime(job.created_at) }}</span></div>
                    <EncodingJobProgress :job="job" :elapsed="elapsedByJobId.get(job.id)" />
                  </div>
                </template>
                <template #empty>
                  <EmptyState compact><p>{{ t('pages.baitaiPage.noJobsMatch') }}</p><button class="encoding-button" @click="clearFilters">{{ t('pages.baitaiPage.ux.clearFilters') }}</button></EmptyState>
                </template>
              </DataTable>
            </div>
          <!-- Detail panel (shown when a job is selected) -->
          <div
            v-if="selectedJob"
            id="encoding-job-detail" tabindex="-1" role="region" @keydown.esc="closeDetail" :aria-label="t('pages.baitaiPage.jobDetail')"
            class="encoding-detail bg-admin-surface border border-admin-border rounded-xl overflow-hidden min-w-0"
            :class="sideDock ? 'encoding-detail-side' : 'w-full'"
          >
            <!-- Panel header -->
            <div class="flex flex-wrap items-center justify-between gap-3 px-4 py-3 border-b border-admin-border">
              <span class="flex items-center gap-2 text-[11px] font-bold uppercase tracking-widest text-admin-muted">
                {{ t('pages.baitaiPage.jobDetail') }}
                <Badge :variant="statusVariant(selectedJob.status)" size="xs">{{ selectedJob.status }}</Badge>
                <span class="text-admin-muted font-normal normal-case tracking-normal">{{ t('pages.baitaiPage.jobNumber', { id: selectedJob.id }) }}</span>
              </span>
              <div class="flex flex-wrap items-center gap-2">
                <div v-if="contentWidth >= 1100" class="flex items-center gap-1" role="group" :aria-label="t('pages.baitaiPage.ariaDetailPanelPosition')">
                  <button class="encoding-button" :aria-pressed="dockPosition === 'bottom'" :title="t('pages.baitaiPage.dockBottom')" @click="setDock('bottom')">{{ t('pages.baitaiPage.ux.below') }}</button>
                  <button class="encoding-button" :aria-pressed="dockPosition === 'right'" :title="t('pages.baitaiPage.dockRight')" @click="setDock('right')">{{ t('pages.baitaiPage.ux.beside') }}</button>
                </div>
                <!-- Preview toggle -->
                <button
                  class="encoding-button"
                  :class="showPreview ? 'text-admin-accent' : ''"
                  :title="showPreview ? t('pages.baitaiPage.hidePreview') : t('pages.baitaiPage.showPreview')"
                  :aria-label="showPreview ? t('pages.baitaiPage.hidePreview') : t('pages.baitaiPage.showPreview')"
                  :aria-pressed="showPreview"
                  @click="togglePreview"
                >
                  <span :class="showPreview ? 'i-carbon-view' : 'i-carbon-view-off'" />
                </button>
                <button
                  class="encoding-button"
                  :aria-label="t('pages.baitaiPage.ariaCloseDetailPanel')"
                  @click="closeDetail"
                ><span class="i-carbon-close" aria-hidden="true" /></button>
              </div>
            </div>

            <!-- Panel body -->
            <div
              class="encoding-detail-body grid gap-5 p-4"
            >
              <!-- Col 1: Preview + identity -->
              <div class="flex flex-col gap-3 min-w-0">
                <!-- Preview area -->
                <div
                  class="relative rounded-lg overflow-hidden bg-gradient-to-br from-slate-700 to-slate-800 aspect-video flex items-center justify-center"
                >
                  <!-- Preview hidden state -->
                  <template v-if="!showPreview">
                    <span class="i-carbon-view-off text-white/30 text-2xl" />
                    <span class="absolute bottom-2 text-white/40 text-[11px]">{{ t('pages.baitaiPage.previewHidden') }}</span>
                  </template>

                  <!-- Image preview (avif / jxl) -->
                  <template v-else-if="selectedJob.kind === 'avif' || selectedJob.kind === 'jxl'">
                    <img
                      :src="imageSrc(selectedJob)"
                      class="absolute inset-0 w-full h-full object-cover"
                      :alt="selectedJob.media_filename"
                      loading="lazy"
                      @error="handlePreviewError"
                    >
                    <!-- Fallback icon shown when img loads (it'll be covered by img) or on error -->
                    <span class="relative z-10 i-carbon-image text-white/40 text-3xl" />
                  </template>

                  <!-- Blender jobs: no in-browser preview available -->
                  <template v-else-if="selectedJob.kind === 'blender'">
                    <span class="i-carbon-cube text-white/30 text-2xl" />
                    <span class="absolute bottom-2 text-white/40 text-[11px]">{{ t('pages.baitaiPage.noPreview') }}</span>
                  </template>

                  <!-- Video preview -->
                  <template v-else>
                    <!-- Poster + play button; clicking swaps in the actual player -->
                    <template v-if="!videoExpanded">
                      <!-- Poster thumbnail (may 404 → hidden by onerror) -->
                      <img
                        :src="videoPosterUrl(selectedJob)"
                        class="absolute inset-0 w-full h-full object-cover"
                        :alt="t('pages.baitaiPage.posterAlt', { name: selectedJob.media_filename })"
                        loading="lazy"
                        @error="handlePreviewError"
                      >
                      <!-- Play button overlay -->
                      <button
                        class="relative z-10 w-11 h-11 rounded-full bg-black/50 hover:bg-black/70 flex items-center justify-center transition-colors"
                        :title="t('pages.baitaiPage.loadAndPlayVideo')"
                        @click="videoExpanded = true"
                      >
                        <span class="i-carbon-play-filled text-white text-lg ml-0.5" />
                      </button>
                    </template>

                    <!-- On-demand video player — only mounted when user clicks play -->
                    <video
                      v-else
                      class="absolute inset-0 w-full h-full object-cover"
                      controls
                      autoplay
                      :src="mediaUrl(selectedJob)"
                    />
                  </template>
                </div>

                <!-- Identity -->
                <div>
                  <div class="font-mono text-[13px] font-semibold text-admin-fg break-all">{{ selectedJob.media_filename }}</div>
                  <div class="text-xs text-admin-muted mt-0.5">
                    {{ [selectedJob.space, kindLabel(selectedJob.kind)].filter(Boolean).join(' · ') }}
                    {{ selectedJob.kind === 'video' ? t('pages.baitaiPage.jobTypeTranscode') : selectedJob.kind === 'blender' ? t('pages.baitaiPage.jobTypeRender') : t('pages.baitaiPage.jobTypeEncode') }}
                  </div>
                </div>

                <dl class="grid text-xs gap-x-2 gap-y-1" style="grid-template-columns: 72px 1fr">
                  <template v-if="selectedJob.kind === 'video' && selectedJob.source_specs">
                    <dt class="text-admin-muted">{{ t('pages.baitaiPage.detailSource') }}</dt>
                    <dd class="text-admin-fg m-0 font-mono text-[11px]">{{ sourceSpecsLine(selectedJob) }}</dd>
                  </template>
                  <dt class="text-admin-muted">{{ t('pages.baitaiPage.colAttempts') }}</dt>
                  <dd class="text-admin-fg m-0">{{ selectedJob.attempts }}</dd>
                  <dt class="text-admin-muted">{{ t('pages.baitaiPage.detailBackend') }}</dt>
                  <dd class="text-admin-fg m-0">{{ selectedJob.backend }}</dd>
                  <dt class="text-admin-muted">{{ t('pages.baitaiPage.detailOutput') }}</dt>
                  <dd class="font-mono text-[11px] text-admin-muted m-0 break-all">{{ selectedJob.output_path ?? '—' }}</dd>
                  <dt class="text-admin-muted">{{ t('pages.baitaiPage.detailCreated') }}</dt>
                  <dd class="text-admin-fg m-0">{{ formatTs(selectedJob.created_at) }}</dd>
                  <dt class="text-admin-muted">{{ t('pages.baitaiPage.detailStarted') }}</dt>
                  <dd class="text-admin-fg m-0">{{ formatTs(selectedJob.claimed_at) }}</dd>
                  <dt class="text-admin-muted">{{ t('pages.baitaiPage.detailCompleted') }}</dt>
                  <dd class="text-admin-fg m-0">{{ formatTs(selectedJob.completed_at) }}</dd>
                  <!-- Live elapsed for the selected job when processing -->
                  <template v-if="selectedJob.status === 'processing' && elapsedByJobId.get(selectedJob.id)">
                    <dt class="text-admin-muted">{{ t('pages.baitaiPage.detailElapsed') }}</dt>
                    <dd class="text-admin-accent font-mono m-0 tabular-nums">{{ elapsedByJobId.get(selectedJob.id) }}</dd>
                  </template>
                </dl>
              </div>

              <!-- Col 2: Encode settings + attempt timeline -->
              <div class="flex flex-col gap-4 min-w-0">
                <!-- Encode settings — generic per-kind chips.
                     params is a Record<string, unknown> whose shape varies by kind:
                     video → {normalize, optimize, crf, av1, max_height}
                     blender → {frame, format, engine}
                     Image kinds (avif/jxl) carry no params and show a note instead. -->
                <div v-if="manualEncodingLabel(selectedJob)" class="rounded-lg border border-admin-border bg-admin-bg px-3 py-2 text-xs text-admin-fg">
                  Recipe: <strong>{{ manualEncodingLabel(selectedJob) }}</strong>
                </div>
                <div v-if="visibleParams(selectedJob).length > 0">
                  <div class="text-[11px] font-bold uppercase tracking-widest text-admin-muted mb-2">{{ t('pages.baitaiPage.encodeSettings') }}</div>
                  <div class="flex flex-wrap gap-1.5">
                    <span
                      v-for="[key, val] in visibleParams(selectedJob)"
                      :key="key"
                      class="text-[11.5px] bg-admin-accent-soft text-admin-muted rounded-md px-2 py-0.5 font-medium"
                      :class="val === false || val === null ? 'line-through opacity-50' : ''"
                    >{{ key }}: {{ val === null ? '—' : String(val) }}</span>
                  </div>
                </div>
                <div v-else-if="selectedJob.kind === 'avif' || selectedJob.kind === 'jxl'" class="text-xs text-admin-muted italic">{{ t('pages.baitaiPage.imageEncodeNoParams') }}</div>

                <div v-if="selectedJob.status === 'done' && selectedJob.outputs?.length">
                  <div class="text-[11px] font-bold uppercase tracking-widest text-admin-muted mb-2">Outputs</div>
                  <div class="flex flex-wrap gap-2">
                    <a
                      v-for="output in selectedJob.outputs"
                      :key="output.format"
                      :data-testid="`encoding-output-${output.format}`"
                      :href="output.url"
                      target="_blank"
                      rel="noopener"
                      class="inline-flex items-center gap-1.5 rounded-lg border border-admin-border bg-admin-surface px-2.5 py-1.5 text-xs font-semibold text-admin-accent hover:bg-admin-hover"
                    >
                      <span class="i-carbon-launch" />
                      {{ output.format.toUpperCase() }}
                    </a>
                  </div>
                </div>
                <p
                  v-if="selectedJob.status === 'done' && (selectedJob.kind === 'avif' || selectedJob.kind === 'jxl')"
                  class="text-[11px] leading-relaxed text-admin-muted"
                >
                  If no smaller image was produced, no encoded file is available.
                </p>

                <!-- Attempt timeline -->
                <div v-if="selectedJob.error_log && selectedJob.error_log.length > 0">
                  <div class="text-[11px] font-bold uppercase tracking-widest text-admin-muted mb-2">
                    {{ t('pages.baitaiPage.attemptsOf', { n: selectedJob.attempts }) }}
                    <span v-if="selectedJob.status === 'failed'">{{ t('pages.baitaiPage.exhausted') }}</span>
                  </div>
                  <div class="flex flex-col">
                    <div
                      v-for="entry in [...selectedJob.error_log].sort((a, b) => a.attempt - b.attempt)"
                      :key="entry.attempt"
                      class="flex gap-2 py-1.5 text-xs"
                    >
                      <span class="w-4 h-4 rounded-full flex-none bg-red-500 flex items-center justify-center text-white text-[9px] mt-0.5">&#x2715;</span>
                      <div>
                        <span class="font-medium text-admin-fg">{{ t('pages.baitaiPage.attemptN', { n: entry.attempt }) }}</span>
                        <span class="text-admin-muted"> · {{ entry.summary }}</span>
                        <div class="text-admin-muted mt-0.5">{{ relativeTime(entry.at) }} · {{ formatTs(entry.at) }}</div>
                      </div>
                    </div>
                  </div>
                </div>
              </div>

              <!-- Col 3: Failure diagnostics -->
              <div class="flex flex-col gap-3 min-w-0">
                <template v-if="selectedJob.status === 'failed'">
                  <div>
                    <div class="flex items-center gap-2 mb-1.5">
                      <div class="text-[11px] font-bold uppercase tracking-widest text-admin-muted">{{ t('pages.baitaiPage.whyItFailed') }}</div>
                      <template v-if="lastErrorEntry(selectedJob)">
                        <span class="text-[11px] font-semibold text-red-600 bg-red-50 px-1.5 py-0.5 rounded">
                          {{ t('pages.baitaiPage.exitCodeStage', { code: lastErrorEntry(selectedJob)!.exit_code ?? '?', stage: lastErrorEntry(selectedJob)!.stage }) }}
                        </span>
                      </template>
                    </div>
                    <div v-if="lastErrorEntry(selectedJob)" class="text-sm text-admin-fg font-medium mb-3">
                      {{ lastErrorEntry(selectedJob)!.summary }}
                    </div>
                    <div v-else-if="selectedJob.last_error" class="text-sm text-admin-fg font-medium mb-3">
                      {{ selectedJob.last_error }}
                    </div>
                  </div>

                  <!-- Full log block -->
                  <div v-if="lastErrorEntry(selectedJob)?.log">
                    <div class="text-[11px] font-bold uppercase tracking-widest text-admin-muted mb-1.5">{{ t('pages.baitaiPage.fullLog') }}</div>
                    <pre class="bg-slate-900 text-slate-300 rounded-lg px-3 py-2.5 font-mono text-[11px] leading-relaxed max-h-48 overflow-auto whitespace-pre-wrap break-all">{{ lastErrorEntry(selectedJob)!.log }}</pre>
                  </div>

                  <div class="flex items-center justify-between mt-1">
                    <span class="text-xs text-admin-muted">{{ t('pages.baitaiPage.attemptsExhausted', { n: selectedJob.attempts }) }}</span>
                    <button
                      class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-admin-accent text-white text-sm font-medium hover:bg-admin-accent/90 transition-colors disabled:opacity-50"
                      :disabled="retrying"
                      @click="handleRetry(selectedJob)"
                    >
                      <span class="i-carbon-renew text-base" :class="retrying ? 'animate-spin' : ''" />
                      {{ retrying ? t('pages.baitaiPage.retrying') : t('pages.baitaiPage.retryJob') }}
                    </button>
                  </div>
                </template>

                <template v-else-if="selectedJob.status === 'canceled'">
                  <div class="text-xs text-admin-muted italic py-2">{{ t('pages.baitaiPage.jobCanceled') }}</div>
                </template>

                <template v-else>
                  <div class="text-xs text-admin-muted italic py-2">
                    <template v-if="selectedJob.status === 'done'">{{ t('pages.baitaiPage.jobDone') }}</template>
                    <template v-else-if="selectedJob.status === 'processing'">{{ t('pages.baitaiPage.jobProcessing') }}</template>
                    <template v-else>{{ t('pages.baitaiPage.jobQueued') }}</template>
                  </div>

                  <!-- Cancel action for pending / processing jobs -->
                  <div
                    v-if="selectedJob.status === 'pending' || selectedJob.status === 'processing'"
                    class="flex items-center justify-end mt-1"
                  >
                    <button
                      class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border border-admin-border bg-admin-surface text-admin-fg text-sm font-medium hover:bg-admin-hover transition-colors disabled:opacity-50"
                      :disabled="canceling"
                      @click="handleCancel(selectedJob)"
                    >
                      <span class="i-carbon-close text-base" />
                      {{ canceling ? t('pages.baitaiPage.canceling') : t('pages.baitaiPage.cancelJob') }}
                    </button>
                  </div>
                </template>
              </div>
            </div>
          </div>
        </div>
        </template>
      </template>
    </div>
  </div>
</template>

<style scoped>
.encoding-header { flex-wrap: wrap; padding: 1.25rem clamp(1rem, 3vw, 2rem); }
.encoding-tabs { padding-inline: clamp(1rem, 3vw, 2rem); }
.encoding-body { padding: 1.25rem clamp(1rem, 3vw, 2rem); }
.encoding-notice { display: flex; align-items: center; gap: .75rem; padding: .875rem 1rem; border: 1px solid var(--admin-border); border-radius: .75rem; }
.encoding-button { display: inline-flex; align-items: center; justify-content: center; gap: .375rem; min-height: 2.25rem; min-width: 2.25rem; padding: .375rem .75rem; border: 1px solid var(--admin-border); border-radius: .5rem; font-size: .75rem; font-weight: 500; color: var(--admin-fg); }
.encoding-button:hover { background: var(--admin-hover); }
.encoding-button[aria-pressed="true"] { color: var(--admin-accent); background: var(--admin-accent-soft); }
.encoding-button[aria-disabled="true"], .encoding-button:disabled { opacity: .6; cursor: default; }
.encoding-file { min-height: 2rem; }
.encoding-file:hover { text-decoration: underline; }
.encoding-detail { container-type: inline-size; }
.encoding-workspace :deep([data-row-key][aria-expanded="true"]) { background: var(--admin-accent-soft); box-shadow: inset 3px 0 0 var(--admin-accent); }
.encoding-detail-side { flex: 0 0 440px; align-self: flex-start; }
.encoding-detail-body { grid-template-columns: minmax(0, 1fr); }
@container (min-width: 720px) {
  .encoding-detail-body { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); }
}
@container (min-width: 1000px) {
  .encoding-detail-body { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) minmax(0, 1.2fr); }
}
</style>
