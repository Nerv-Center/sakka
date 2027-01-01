import { ref, computed, onUnmounted } from 'vue'
import { listBaitaiJobs } from '@/api/client'
import type { BaitaiJobView } from '@/api/types'
import { toErrorMessage } from '@/utils/error'

// ── Live updates ──────────────────────────────────────────────────────────────

/** SSE stream of job-state changes (server pushes progress and transitions). */
const EVENTS_URL = '/api/admin/baitai/events'
/** Fallback reconcile cadence while the SSE connection is DOWN. */
const FALLBACK_POLL_MS = 15_000
/** Worker availability can change without a job event. */
const HEALTH_POLL_MS = 60_000
/** Coalesce a burst of status-change events into one list refetch. */
const REFRESH_DEBOUNCE_MS = 250
/** Milliseconds between local clock ticks for elapsed processing time. */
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
  const refreshing = ref(false)
  const stale = ref(false)
  const error = ref('')
  /** Unix ms of last successful server sync; 0 = never. */
  const lastSyncedAt = ref(0)
  /** Reactive wall clock, updated every second while jobs are active. */
  const now = ref(Date.now())
  /** Whether the live SSE channel is currently connected. */
  const connected = ref(false)

  // ── Timer / connection handles ──────────────────────────────────────────────

  let tickTimer: ReturnType<typeof setInterval> | null = null
  let reconcileCadence = 0
  let reconcileTimer: ReturnType<typeof setInterval> | null = null
  let refreshDebounce: ReturnType<typeof setTimeout> | null = null
  let es: EventSource | null = null
  let streamLost = false
  let disposed = false
  let inFlight: Promise<void> | null = null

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

  function stopReconcile() {
    if (reconcileTimer !== null) { clearInterval(reconcileTimer); reconcileTimer = null }
  }
  /** Reconcile availability even when an idle SSE stream has no job events. */
  function startReconcile() {
    if (disposed) return
    const cadence = connected.value ? HEALTH_POLL_MS : FALLBACK_POLL_MS
    if (reconcileTimer !== null && reconcileCadence === cadence) return
    stopReconcile()
    reconcileCadence = cadence
    reconcileTimer = setInterval(() => {
      void refresh()
      startEvents()
    }, cadence)
  }

  /** Coalesce rapid status-change events into a single list refetch. */
  function scheduleRefresh() {
    if (refreshDebounce !== null) return
    refreshDebounce = setTimeout(async () => {
      // An event may be newer than an already-running snapshot request.
      // Reconcile after it finishes instead of joining that stale request.
      if (inFlight) await inFlight
      refreshDebounce = null
      await refresh()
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
    if (disposed || es !== null) return
    startReconcile()
    if (typeof EventSource === 'undefined') return
    es = new EventSource(EVENTS_URL)
    es.onopen = () => {
      connected.value = true
      startReconcile()
      // Jobs changed while there was no stream, and a refresh may have failed.
      if (streamLost) {
        streamLost = false
        void refresh({ afterChange: true })
      }
    }
    es.onmessage = (e: MessageEvent) => {
      try { applyEvent(JSON.parse(e.data as string) as BaitaiEvent) } catch { /* ignore malformed */ }
    }
    es.onerror = () => {
      // The browser opens a lost connection again, but gives up when the server
      // answers with an error, as a proxy does while Sakka restarts. The next
      // reconcile then opens a new one.
      if (es?.readyState === EventSource.CLOSED) es = null
      streamLost = true
      connected.value = false
      startReconcile()
    }
  }
  function stopEvents() {
    if (es !== null) { es.close(); es = null }
    connected.value = false
  }

  // ── Public API ────────────────────────────────────────────────────────────

  /** Fetch the latest queue state from the server (full enriched list). */
  function refresh({ afterChange = false } = {}): Promise<void> {
    if (disposed) return Promise.resolve()
    if (inFlight) return afterChange ? inFlight.then(() => refresh()) : inFlight
    refreshing.value = true
    inFlight = (async () => {
      try {
        const res = await listBaitaiJobs(100)
        if (disposed) return
        jobs.value = res.jobs
        encoderOnline.value = res.encoder_online
        lastSyncedAt.value = Date.now()
        now.value = Date.now()
        error.value = ''
        stale.value = false
        syncTick()
      } catch (e: unknown) {
        if (!disposed) {
          error.value = toErrorMessage(e, 'Could not load encoder queue. Reload the page to try again.')
          stale.value = true
        }
      } finally {
        refreshing.value = false
        inFlight = null
      }
    })()
    return inFlight
  }

  /** Initial load: fetch once, then open the live SSE channel. */
  async function initialLoad() {
    loading.value = true
    await refresh()
    if (disposed) return
    loading.value = false
    startEvents()
  }

  // ── Derived state ─────────────────────────────────────────────────────────

  /**
   * Live elapsed time (mm:ss) for each processing job, keyed by job id.
   * Recomputed every second via the `now` ticker.
   */
  const elapsedByJobId = computed<Map<number, string>>(() => {
    const map = new Map<number, string>()
    for (const job of jobs.value) {
      if (job.status === 'processing' && job.claimed_at != null) {
        map.set(job.id, formatElapsed(now.value - job.claimed_at * 1000))
      }
    }
    return map
  })

  // ── Cleanup ────────────────────────────────────────────────────────────────

  onUnmounted(() => {
    disposed = true
    stopTick()
    stopReconcile()
    stopEvents()
    if (refreshDebounce !== null) { clearTimeout(refreshDebounce); refreshDebounce = null }
  })

  return {
    // State
    jobs,
    encoderOnline,
    loading,
    refreshing,
    stale,
    error,
    lastSyncedAt,
    now,
    connected,
    // Derived
    elapsedByJobId,
    // Methods
    refresh,
    initialLoad,
  }
}
