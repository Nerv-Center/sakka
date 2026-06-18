import { ref, computed, onUnmounted } from 'vue'
import { listBaitaiJobs } from '@/api/client'
import type { BaitaiJobView } from '@/api/types'
import { toErrorMessage } from '@/utils/error'

// ── Polling / ticker intervals ───────────────────────────────────────────────

/** Seconds between full server reconciles while active jobs exist. */
const RECONCILE_MS = 8_000
/** Milliseconds between local clock ticks for live elapsed / "synced Ns ago". */
const TICK_MS = 1_000

// ── Pure helpers (unit-testable, no Vue dependencies) ───────────────────────

/** Returns true when any job is in a state that warrants polling. */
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

// ── Composable ───────────────────────────────────────────────────────────────

export function useBaitaiQueue() {
  // ── State ──────────────────────────────────────────────────────────────────

  const jobs = ref<BaitaiJobView[]>([])
  const encoderOnline = ref(false)
  const loading = ref(true)
  const error = ref('')
  /** Unix ms of last successful server sync; 0 = never. */
  const lastSyncedAt = ref(0)
  /** Reactive wall clock, updated every second while polling is active. */
  const now = ref(Date.now())

  // ── Timer handles ─────────────────────────────────────────────────────────

  let tickTimer: ReturnType<typeof setInterval> | null = null
  let reconcileTimer: ReturnType<typeof setInterval> | null = null

  // ── Internal helpers ──────────────────────────────────────────────────────

  function stopTick() {
    if (tickTimer !== null) {
      clearInterval(tickTimer)
      tickTimer = null
    }
  }

  function stopReconcile() {
    if (reconcileTimer !== null) {
      clearInterval(reconcileTimer)
      reconcileTimer = null
    }
  }

  function startTickIfNeeded() {
    if (tickTimer !== null) return
    tickTimer = setInterval(() => {
      now.value = Date.now()
    }, TICK_MS)
  }

  function startReconcileIfNeeded() {
    if (reconcileTimer !== null) return
    reconcileTimer = setInterval(() => {
      // refresh() will re-evaluate active status and stop timers if idle
      void refresh()
    }, RECONCILE_MS)
  }

  function syncTimers() {
    if (hasActiveJobs(jobs.value)) {
      startTickIfNeeded()
      startReconcileIfNeeded()
    } else {
      // Queue went idle — stop both timers to avoid wasted work
      stopTick()
      stopReconcile()
    }
  }

  // ── Public API ────────────────────────────────────────────────────────────

  /** Fetch the latest queue state from the server. */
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
    syncTimers()
  }

  /** Initial load (sets `loading` to false when done). */
  async function initialLoad() {
    loading.value = true
    await refresh()
    loading.value = false
  }

  // ── Derived state ─────────────────────────────────────────────────────────

  /** Whether the polling loop is currently running. */
  const polling = computed(() => reconcileTimer !== null)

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

  /** "synced Xs ago" string, updated every second while polling. */
  const syncedAgoLabel = computed(() =>
    lastSyncedAt.value === 0
      ? 'never synced'
      : formatSyncedAgo(now.value, lastSyncedAt.value),
  )

  // ── Cleanup ────────────────────────────────────────────────────────────────

  onUnmounted(() => {
    stopTick()
    stopReconcile()
  })

  return {
    // State
    jobs,
    encoderOnline,
    loading,
    error,
    lastSyncedAt,
    now,
    // Derived
    polling,
    elapsedByJobId,
    syncedAgoLabel,
    // Methods
    refresh,
    initialLoad,
  }
}
