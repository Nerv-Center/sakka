import { ref, computed, onUnmounted } from 'vue'
import { listBaitaiJobs } from '@/api/client'
import type { BaitaiJobView } from '@/api/types'
import { toErrorMessage } from '@/utils/error'

// ── Live updates ──────────────────────────────────────────────────────────────

/** SSE stream of job-state changes (server pushes; no blind polling). */
const EVENTS_URL = '/api/admin/baitai/events'
/** Fallback reconcile cadence while the SSE connection is DOWN. */
const FALLBACK_POLL_MS = 15_000
/** Coalesce a burst of status-change events into one list refetch. */
const REFRESH_DEBOUNCE_MS = 250
/** Milliseconds between local clock ticks for live elapsed / "synced Ns ago". */
const TICK_MS = 1_000

// ── Pure helpers (unit-testable, no Vue dependencies) ───────────────────────

/** Returns true when any job is in a state that warrants the elapsed ticker. */
export function hasActiveJobs(jobs: BaitaiJobView[]): boolean {
  return jobs.some(j => j.status === 'pending' || j.status === 'processing')
}

/** Format a duration in milliseconds as "mm:ss" (e.g. 125000 → "2:05"). */
export function formatElapsed(ms: number): string {
  const totalSec = Math.max(0, Math.floor(ms / 1000))
  const min = Math.floor(totalSec / 60)
  const sec = totalSec % 60
  return `${min}:${sec.toString().padStart(2, '0')}`
}

/** Format how many seconds have elapsed since `syncedAt` (unix ms) as "Xs ago". */
export function formatSyncedAgo(nowMs: number, syncedAt: number): string {
  const sec = Math.max(0, Math.floor((nowMs - syncedAt) / 1000))
  if (sec < 60) return `${sec}s ago`
  const min = Math.floor(sec / 60)
  return `${min}m ago`
}

/** A live job-state change pushed over SSE. */
export interface BaitaiEvent {
  job_id: number
  status: string
  progress: number
}

/**
 * Decide how a pushed event updates the in-memory list. Returns `'patch'` when
 * the event is a progress tick for a job already in the same status (cheap,
 * in-place), or `'refetch'` when it's a new job or a status transition (the
 * enriched row — claimed_at, error_log, source_specs — must be re-fetched).
 * Pure so it can be unit-tested without Vue or a live EventSource.
 */
export function classifyEvent(jobs: BaitaiJobView[], ev: BaitaiEvent): 'patch' | 'refetch' {
  const job = jobs.find(j => j.id === ev.job_id)
  return job && job.status === ev.status ? 'patch' : 'refetch'
}

// ── Composable ───────────────────────────────────────────────────────────────

export function useBaitaiQueue() {
  // ── State ──────────────────────────────────────────────────────────────────

  const jobs = ref<BaitaiJobView[]>([])
  const encoderOnline = ref(false)
  const loading = ref(true)
  const error = ref('')
  /** Unix ms of last successful server sync; 0 = never. */
  const lastSyncedAt = ref(0)
  /** Reactive wall clock, updated every second while jobs are active. */
  const now = ref(Date.now())
  /** Whether the live SSE channel is currently connected. */
  const connected = ref(false)

  // ── Timer / connection handles ──────────────────────────────────────────────

  let tickTimer: ReturnType<typeof setInterval> | null = null
  let fallbackTimer: ReturnType<typeof setInterval> | null = null
  let refreshDebounce: ReturnType<typeof setTimeout> | null = null
  let es: EventSource | null = null

  // ── Internal helpers ──────────────────────────────────────────────────────

  function stopTick() {
    if (tickTimer !== null) { clearInterval(tickTimer); tickTimer = null }
  }
  function startTickIfNeeded() {
    if (tickTimer !== null) return
    tickTimer = setInterval(() => { now.value = Date.now() }, TICK_MS)
  }
  /** The elapsed ticker only needs to run while a job is pending/processing. */
  function syncTick() {
    if (hasActiveJobs(jobs.value)) startTickIfNeeded()
    else stopTick()
  }

  function stopFallback() {
    if (fallbackTimer !== null) { clearInterval(fallbackTimer); fallbackTimer = null }
  }
  /** Slow reconcile loop used only while the SSE connection is down. */
  function startFallbackIfNeeded() {
    if (fallbackTimer !== null) return
    fallbackTimer = setInterval(() => { void refresh() }, FALLBACK_POLL_MS)
  }

  /** Coalesce rapid status-change events into a single list refetch. */
  function scheduleRefresh() {
    if (refreshDebounce !== null) return
    refreshDebounce = setTimeout(() => {
      refreshDebounce = null
      void refresh()
    }, REFRESH_DEBOUNCE_MS)
  }

  function applyEvent(ev: BaitaiEvent) {
    if (classifyEvent(jobs.value, ev) === 'patch') {
      const job = jobs.value.find(j => j.id === ev.job_id)
      if (job) job.progress = ev.progress
    } else {
      scheduleRefresh()
    }
  }

  function startEvents() {
    if (es !== null || typeof EventSource === 'undefined') return
    es = new EventSource(EVENTS_URL)
    es.onopen = () => { connected.value = true; stopFallback() }
    es.onmessage = (e: MessageEvent) => {
      try { applyEvent(JSON.parse(e.data as string) as BaitaiEvent) } catch { /* ignore malformed */ }
    }
    es.onerror = () => {
      // The browser auto-reconnects; until it does, reconcile slowly so the
      // queue doesn't go stale.
      connected.value = false
      startFallbackIfNeeded()
    }
  }
  function stopEvents() {
    if (es !== null) { es.close(); es = null }
    connected.value = false
  }

  // ── Public API ────────────────────────────────────────────────────────────

  /** Fetch the latest queue state from the server (full enriched list). */
  async function refresh() {
    error.value = ''
    try {
      const res = await listBaitaiJobs(100)
      jobs.value = res.jobs
      encoderOnline.value = res.encoder_online
      lastSyncedAt.value = Date.now()
      now.value = Date.now()
    } catch (e: unknown) {
      error.value = toErrorMessage(e, 'Failed to load encoder queue')
    }
    syncTick()
  }

  /** Initial load: fetch once, then open the live SSE channel. */
  async function initialLoad() {
    loading.value = true
    await refresh()
    loading.value = false
    startEvents()
  }

  // ── Derived state ─────────────────────────────────────────────────────────

  /** Whether the live update channel is connected (drives the live pill). */
  const polling = computed(() => connected.value)

  /**
   * Live elapsed time (mm:ss) for each processing job, keyed by job id.
   * Recomputed every second via the `now` ticker.
   */
  const elapsedByJobId = computed<Map<number, string>>(() => {
    const map = new Map<number, string>()
    for (const job of jobs.value) {
      if (job.status === 'processing' && job.claimed_at !== null) {
        map.set(job.id, formatElapsed(now.value - job.claimed_at * 1000))
      }
    }
    return map
  })

  /** "synced Xs ago" string, updated every second while active. */
  const syncedAgoLabel = computed(() =>
    lastSyncedAt.value === 0
      ? 'never synced'
      : formatSyncedAgo(now.value, lastSyncedAt.value),
  )

  // ── Cleanup ────────────────────────────────────────────────────────────────

  onUnmounted(() => {
    stopTick()
    stopFallback()
    stopEvents()
    if (refreshDebounce !== null) { clearTimeout(refreshDebounce); refreshDebounce = null }
  })

  return {
    // State
    jobs,
    encoderOnline,
    loading,
    error,
    lastSyncedAt,
    now,
    connected,
    // Derived
    polling,
    elapsedByJobId,
    syncedAgoLabel,
    // Methods
    refresh,
    initialLoad,
  }
}
