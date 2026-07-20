<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import { useI18n } from 'vue-i18n'
import PageHeader from '@/components/ui/PageHeader.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import Badge from '@/components/ui/Badge.vue'
import { useBaitaiQueue } from '@/composables/useBaitaiQueue'
import { retryBaitaiJob, cancelBaitaiJob } from '@/api/client'
import type { BaitaiJobView, BaitaiErrorLogEntry } from '@/api/types'

const { t } = useI18n()

// ── Live queue composable ──────────────────────────────────────────────────

const {
  jobs,
  encoderOnline,
  loading,
  error,
  polling,
  elapsedByJobId,
  syncedAgoLabel,
  refresh,
  initialLoad,
} = useBaitaiQueue()

onMounted(() => { void initialLoad() })

async function handleRefresh() {
  // refresh() resets the poll timer internally; error is cleared inside refresh()
  await refresh()
}

// ── Filters ─────────────────────────────────────────────────────────────────

type StatusFilter = 'all' | 'pending' | 'processing' | 'done' | 'failed' | 'canceled'
type KindFilter = 'all' | 'image' | 'video' | 'blender'

const statusFilter = ref<StatusFilter>('all')
const kindFilter = ref<KindFilter>('all')

const counts = computed(() => ({
  all: jobs.value.length,
  pending: jobs.value.filter(j => j.status === 'pending').length,
  processing: jobs.value.filter(j => j.status === 'processing').length,
  done: jobs.value.filter(j => j.status === 'done').length,
  failed: jobs.value.filter(j => j.status === 'failed').length,
  canceled: jobs.value.filter(j => j.status === 'canceled').length,
}))

const filteredJobs = computed(() => {
  return jobs.value.filter(j => {
    const matchStatus = statusFilter.value === 'all' || j.status === statusFilter.value
    const matchKind =
      kindFilter.value === 'all' ||
      (kindFilter.value === 'image' && (j.kind === 'avif' || j.kind === 'jxl')) ||
      (kindFilter.value === 'video' && j.kind === 'video') ||
      (kindFilter.value === 'blender' && j.kind === 'blender')
    return matchStatus && matchKind
  })
})

// ── Detail panel ─────────────────────────────────────────────────────────────

const DOCK_KEY = 'baitai-panel-dock'
const dockPosition = ref<'bottom' | 'right'>(
  (localStorage.getItem(DOCK_KEY) as 'bottom' | 'right') ?? 'bottom',
)
function setDock(pos: 'bottom' | 'right') {
  dockPosition.value = pos
  localStorage.setItem(DOCK_KEY, pos)
}

const selectedJob = ref<BaitaiJobView | null>(null)

function selectJob(job: BaitaiJobView) {
  selectedJob.value = selectedJob.value?.id === job.id ? null : job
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
function selectJobAndResetVideo(job: BaitaiJobView) {
  if (selectedJob.value?.id !== job.id) videoExpanded.value = false
  selectJob(job)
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
    if (selectedJob.value?.id === job.id) {
      const updated = jobs.value.find(j => j.id === job.id)
      selectedJob.value = updated ?? null
    }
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
    if (selectedJob.value?.id === job.id) {
      const updated = jobs.value.find(j => j.id === job.id)
      selectedJob.value = updated ?? null
    }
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
    case 'processing': return 'blue'
    case 'done': return 'emerald'
    case 'failed': return 'red'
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
</script>

<template>
  <PageHeader :title="t('pages.baitaiPage.title')">
    <template #actions>
      <!-- Live indicator: pulsing when the SSE channel is connected, static when reconnecting -->
      <span
        class="inline-flex items-center gap-1.5 px-3 py-1 rounded-full border text-xs font-medium"
        :class="polling
          ? 'border-admin-accent/40 bg-admin-accent-soft text-admin-accent'
          : 'border-admin-border bg-admin-surface text-admin-muted'"
        :title="polling ? t('pages.baitaiPage.liveConnected') : t('pages.baitaiPage.liveReconnecting')"
      >
        <span
          class="w-2 h-2 rounded-full flex-none"
          :class="polling ? 'bg-admin-accent animate-pulse' : 'bg-admin-muted'"
        />
        <template v-if="polling">{{ t('pages.baitaiPage.liveSynced', { ago: syncedAgoLabel }) }}</template>
        <template v-else>{{ syncedAgoLabel }}</template>
      </span>

      <span
        class="inline-flex items-center gap-1.5 px-3 py-1 rounded-full border text-xs font-medium"
        :class="encoderOnline
          ? 'border-emerald-200 bg-emerald-50 text-emerald-700'
          : 'border-admin-border bg-admin-surface text-admin-muted'"
      >
        <span
          class="w-2 h-2 rounded-full flex-none"
          :class="encoderOnline ? 'bg-emerald-500' : 'bg-admin-muted'"
        />
        {{ encoderOnline ? t('pages.baitaiPage.encoderOnline') : t('pages.baitaiPage.encoderOffline') }}
      </span>

      <button
        class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border border-admin-border bg-admin-surface text-admin-fg text-sm font-medium hover:bg-admin-hover transition-colors"
        :title="t('pages.baitaiPage.refresh')"
        @click="handleRefresh"
      >
        <span class="i-carbon-renew text-base" />
        {{ t('pages.baitaiPage.refresh') }}
      </button>
    </template>
  </PageHeader>

  <!-- Page body: owns its own scroll because of the dockable detail panel -->
  <div class="flex-1 overflow-y-auto flex flex-col min-h-0">
    <div class="px-8 py-5 flex-1 flex flex-col min-h-0 gap-4">

      <LoadingPlaceholder v-if="loading" :text="t('pages.baitaiPage.loadingQueue')" />
      <ErrorBanner v-else-if="error" :message="error" @dismiss="error = ''" />

      <template v-else>
        <!-- Filter toolbar -->
        <div class="flex items-center justify-between gap-3 flex-wrap shrink-0">
          <!-- Status filter pills -->
          <div
            class="inline-flex bg-admin-surface border border-admin-border rounded-lg p-0.5 shadow-sm"
            role="group"
            :aria-label="t('pages.baitaiPage.ariaFilterByStatus')"
          >
            <button
              v-for="s in (['all', 'pending', 'processing', 'done', 'failed', 'canceled'] as const)"
              :key="s"
              class="px-3 py-1.5 rounded-md text-xs font-semibold transition-colors flex items-center gap-1.5"
              :class="statusFilter === s
                ? 'bg-admin-accent-soft text-admin-accent'
                : 'text-admin-muted hover:text-admin-fg'"
              :aria-pressed="statusFilter === s"
              @click="statusFilter = s"
            >
              {{ statusFilterLabel(s) }}
              <span class="text-[10px] tabular-nums opacity-70">{{ counts[s] }}</span>
            </button>
          </div>

          <div class="flex items-center gap-3">
            <!-- Kind filter pills -->
            <div
              class="inline-flex bg-admin-surface border border-admin-border rounded-lg p-0.5 shadow-sm"
              role="group"
              :aria-label="t('pages.baitaiPage.ariaFilterByKind')"
            >
              <button
                v-for="k in (['all', 'image', 'video', 'blender'] as const)"
                :key="k"
                class="px-3 py-1.5 rounded-md text-xs font-semibold transition-colors"
                :class="kindFilter === k
                  ? 'bg-admin-accent-soft text-admin-accent'
                  : 'text-admin-muted hover:text-admin-fg'"
                :aria-pressed="kindFilter === k"
                @click="kindFilter = k"
              >
                {{ kindFilterLabel(k) }}
              </button>
            </div>

            <!-- Dock position toggle -->
            <div class="flex items-center gap-2">
              <span class="text-[11.5px] text-admin-muted">{{ t('pages.baitaiPage.panel') }}</span>
              <div
                class="inline-flex bg-admin-surface border border-admin-border rounded-lg p-0.5"
                role="group"
                :aria-label="t('pages.baitaiPage.ariaDetailPanelPosition')"
              >
                <button
                  class="px-2 py-1 rounded-md text-sm transition-colors"
                  :class="dockPosition === 'right'
                    ? 'bg-admin-accent-soft text-admin-accent'
                    : 'text-admin-muted hover:text-admin-fg'"
                  :aria-pressed="dockPosition === 'right'"
                  :title="t('pages.baitaiPage.dockRight')"
                  @click="setDock('right')"
                >&#x25A5;</button>
                <button
                  class="px-2 py-1 rounded-md text-sm transition-colors"
                  :class="dockPosition === 'bottom'
                    ? 'bg-admin-accent-soft text-admin-accent'
                    : 'text-admin-muted hover:text-admin-fg'"
                  :aria-pressed="dockPosition === 'bottom'"
                  :title="t('pages.baitaiPage.dockBottom')"
                  @click="setDock('bottom')"
                >&#x2BD3;</button>
              </div>
            </div>
          </div>
        </div>

        <!-- Retry / cancel error banners -->
        <ErrorBanner v-if="retryError" :message="retryError" @dismiss="retryError = ''" />
        <ErrorBanner v-if="cancelError" :message="cancelError" @dismiss="cancelError = ''" />

        <!-- Main content area: table + optional side panel -->
        <div
          class="flex-1 min-h-0 flex gap-4"
          :class="dockPosition === 'right' ? 'flex-row' : 'flex-col'"
        >
          <!-- Jobs table -->
          <div
            class="bg-admin-surface border border-admin-border rounded-xl shadow-sm overflow-hidden"
            :class="dockPosition === 'right' && selectedJob ? 'flex-1 min-w-0' : 'w-full'"
          >
            <table class="w-full border-collapse">
              <thead>
                <tr>
                  <th class="text-left text-[11px] font-semibold uppercase tracking-wide text-admin-muted px-4 py-2.5 border-b border-admin-border whitespace-nowrap">{{ t('pages.baitaiPage.colFile') }}</th>
                  <th class="text-left text-[11px] font-semibold uppercase tracking-wide text-admin-muted px-4 py-2.5 border-b border-admin-border whitespace-nowrap">{{ t('pages.baitaiPage.colKind') }}</th>
                  <th class="text-left text-[11px] font-semibold uppercase tracking-wide text-admin-muted px-4 py-2.5 border-b border-admin-border whitespace-nowrap">{{ t('pages.baitaiPage.colStatus') }}</th>
                  <th class="text-left text-[11px] font-semibold uppercase tracking-wide text-admin-muted px-4 py-2.5 border-b border-admin-border whitespace-nowrap">{{ t('pages.baitaiPage.colProgress') }}</th>
                  <th class="text-left text-[11px] font-semibold uppercase tracking-wide text-admin-muted px-4 py-2.5 border-b border-admin-border whitespace-nowrap">{{ t('pages.baitaiPage.colAttempts') }}</th>
                  <th class="text-left text-[11px] font-semibold uppercase tracking-wide text-admin-muted px-4 py-2.5 border-b border-admin-border whitespace-nowrap">{{ t('pages.baitaiPage.colCreated') }}</th>
                  <th class="text-left text-[11px] font-semibold uppercase tracking-wide text-admin-muted px-4 py-2.5 border-b border-admin-border whitespace-nowrap"></th>
                </tr>
              </thead>
              <tbody>
                <tr
                  v-for="job in filteredJobs"
                  :key="job.id"
                  class="cursor-pointer border-b border-admin-border last:border-b-0 transition-colors"
                  :class="selectedJob?.id === job.id
                    ? 'bg-red-50/40 [box-shadow:inset_3px_0_0_theme(colors.red.400)]'
                    : 'hover:bg-admin-hover'"
                  @click="selectJobAndResetVideo(job)"
                >
                  <td class="px-4 py-2.5">
                    <span class="font-mono text-xs font-medium text-admin-fg">{{ job.media_filename }}</span>
                    <span v-if="job.space" class="block text-[11px] text-admin-muted mt-0.5">{{ job.space }}</span>
                  </td>
                  <td class="px-4 py-2.5">
                    <span class="text-[10.5px] font-bold uppercase tracking-wide px-1.5 py-0.5 rounded-md bg-admin-accent-soft text-admin-muted">
                      {{ kindLabel(job.kind) }}
                    </span>
                  </td>
                  <td class="px-4 py-2.5">
                    <Badge :variant="statusVariant(job.status)" size="xs" dot>{{ job.status }}</Badge>
                  </td>
                  <td class="px-4 py-2.5">
                    <div class="flex items-center gap-2 min-w-[100px]">
                      <div class="relative flex-1 h-1.5 rounded-full bg-admin-border overflow-hidden">
                        <!-- Server-truth progress bar with smooth CSS transition.
                             For processing jobs a subtle shimmer conveys activity
                             without fabricating progress numbers. -->
                        <div
                          class="h-full rounded-full transition-all duration-700"
                          :class="[
                            job.status === 'done' ? 'bg-emerald-500' : 'bg-admin-accent',
                            job.status === 'processing' ? 'baitai-bar-shimmer' : '',
                          ]"
                          :style="{ width: `${job.progress}%` }"
                        />
                      </div>
                      <!-- Live elapsed for processing jobs; static % otherwise -->
                      <span class="text-xs text-admin-muted tabular-nums w-14 text-right">
                        <template v-if="job.status === 'processing' && elapsedByJobId.get(job.id)">
                          {{ elapsedByJobId.get(job.id) }}
                        </template>
                        <template v-else-if="job.status === 'failed'">—</template>
                        <template v-else>{{ job.progress }}%</template>
                      </span>
                    </div>
                  </td>
                  <td class="px-4 py-2.5 text-xs text-admin-muted tabular-nums">{{ job.attempts }}</td>
                  <td class="px-4 py-2.5 text-xs text-admin-muted tabular-nums">{{ relativeTime(job.created_at) }}</td>
                  <td class="px-4 py-2.5">
                    <button
                      v-if="job.status === 'failed'"
                      class="text-[11.5px] text-admin-accent hover:underline font-medium disabled:opacity-50"
                      :disabled="retrying"
                      @click.stop="handleRetry(job)"
                    >
                      {{ t('pages.baitaiPage.retry') }}
                    </button>
                    <button
                      v-else-if="job.status === 'pending' || job.status === 'processing'"
                      class="text-[11.5px] text-slate-500 hover:underline font-medium disabled:opacity-50"
                      :disabled="canceling"
                      @click.stop="handleCancel(job)"
                    >
                      {{ t('pages.baitaiPage.cancel') }}
                    </button>
                  </td>
                </tr>
                <tr v-if="filteredJobs.length === 0">
                  <td colspan="7">
                    <EmptyState icon="i-carbon-media-library" compact>
                      {{ t('pages.baitaiPage.noJobsMatch') }}
                    </EmptyState>
                  </td>
                </tr>
              </tbody>
            </table>
          </div>

          <!-- Detail panel (shown when a job is selected) -->
          <div
            v-if="selectedJob"
            class="bg-admin-surface border border-admin-border rounded-xl shadow-sm overflow-hidden shrink-0"
            :class="dockPosition === 'right' ? 'w-[520px]' : 'w-full'"
          >
            <!-- Panel header -->
            <div class="flex items-center justify-between px-4 py-2.5 border-b border-admin-border">
              <span class="flex items-center gap-2 text-[11px] font-bold uppercase tracking-widest text-admin-muted">
                {{ t('pages.baitaiPage.jobDetail') }}
                <Badge :variant="statusVariant(selectedJob.status)" size="xs">{{ selectedJob.status }}</Badge>
                <span class="text-admin-muted font-normal normal-case tracking-normal">{{ t('pages.baitaiPage.jobNumber', { id: selectedJob.id }) }}</span>
              </span>
              <div class="flex items-center gap-2">
                <!-- Preview toggle -->
                <button
                  class="inline-flex items-center justify-center w-6 h-6 text-admin-muted hover:text-admin-fg text-base transition-colors rounded"
                  :class="showPreview ? 'text-admin-accent' : ''"
                  :title="showPreview ? t('pages.baitaiPage.hidePreview') : t('pages.baitaiPage.showPreview')"
                  :aria-pressed="showPreview"
                  @click="togglePreview"
                >
                  <span :class="showPreview ? 'i-carbon-view' : 'i-carbon-view-off'" />
                </button>
                <button
                  class="text-admin-muted hover:text-admin-fg text-xs"
                  :aria-label="t('pages.baitaiPage.ariaCloseDetailPanel')"
                  @click="selectedJob = null"
                >&#x2715;</button>
              </div>
            </div>

            <!-- Panel body -->
            <div
              class="overflow-y-auto"
              :class="dockPosition === 'right' ? 'flex flex-col gap-5 p-4' : 'grid gap-5 p-4'"
              :style="dockPosition === 'bottom' ? 'grid-template-columns: 280px 260px 1fr' : ''"
            >
              <!-- Col 1: Preview + identity -->
              <div class="flex flex-col gap-3">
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
              <div class="flex flex-col gap-4">
                <!-- Encode settings — generic per-kind chips.
                     params is a Record<string, unknown> whose shape varies by kind:
                     video → {normalize, optimize, crf, av1, max_height}
                     blender → {frame, format, engine}
                     Image kinds (avif/jxl) carry no params and show a note instead. -->
                <div v-if="selectedJob.params && Object.keys(selectedJob.params as Record<string, unknown>).length > 0">
                  <div class="text-[11px] font-bold uppercase tracking-widest text-admin-muted mb-2">{{ t('pages.baitaiPage.encodeSettings') }}</div>
                  <div class="flex flex-wrap gap-1.5">
                    <span
                      v-for="[key, val] in Object.entries(selectedJob.params as Record<string, unknown>)"
                      :key="key"
                      class="text-[11.5px] bg-admin-accent-soft text-admin-muted rounded-md px-2 py-0.5 font-medium"
                      :class="val === false || val === null ? 'line-through opacity-50' : ''"
                    >{{ key }}: {{ val === null ? '—' : String(val) }}</span>
                  </div>
                </div>
                <div v-else-if="selectedJob.kind === 'avif' || selectedJob.kind === 'jxl'" class="text-xs text-admin-muted italic">{{ t('pages.baitaiPage.imageEncodeNoParams') }}</div>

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
              <div class="flex flex-col gap-3">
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
                      class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border border-slate-300 bg-admin-surface text-slate-600 text-sm font-medium hover:bg-slate-100 transition-colors disabled:opacity-50"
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
    </div>
  </div>
</template>

<style scoped>
/**
 * Shimmer stripe on processing progress bars.
 * Conveys activity without fabricating numeric progress — the bar width
 * is always the server-reported value, only the texture animates.
 */
@keyframes baitai-shimmer {
  0%   { background-position: -200% center; }
  100% { background-position: 200% center; }
}

.baitai-bar-shimmer {
  background-image: linear-gradient(
    90deg,
    var(--color-admin-accent, #3b82f6) 25%,
    color-mix(in srgb, var(--color-admin-accent, #3b82f6) 60%, white) 50%,
    var(--color-admin-accent, #3b82f6) 75%
  );
  background-size: 200% 100%;
  animation: baitai-shimmer 1.8s linear infinite;
}
</style>
