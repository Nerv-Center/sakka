import { describe, it, expect } from 'vitest'
import type { BaitaiJobView } from '@/api/types'
import { hasActiveJobs, formatElapsed, formatSyncedAgo, classifyEvent, type BaitaiEvent } from './useBaitaiQueue'

// Minimal job shape for these unit tests.
function makeJob(status: BaitaiJobView['status']): BaitaiJobView {
  return {
    id: 1,
    media_filename: 'test.mp4',
    space: null,
    backend: 'local',
    kind: 'video',
    status,
    progress: 0,
    attempts: 1,
    last_error: null,
    created_at: 0,
    completed_at: null,
    claimed_at: null,
    params: null,
    output_path: null,
    error_log: null,
    source_specs: null,
  }
}

// ── hasActiveJobs ────────────────────────────────────────────────────────────

describe('hasActiveJobs', () => {
  it('returns false for an empty list', () => {
    expect(hasActiveJobs([])).toBe(false)
  })

  it('returns true when any job is pending', () => {
    expect(hasActiveJobs([makeJob('done'), makeJob('pending')])).toBe(true)
  })

  it('returns true when any job is processing', () => {
    expect(hasActiveJobs([makeJob('failed'), makeJob('processing')])).toBe(true)
  })

  it('returns false when all jobs are done or failed', () => {
    expect(hasActiveJobs([makeJob('done'), makeJob('failed'), makeJob('done')])).toBe(false)
  })

  it('returns false when a job is canceled (canceled is terminal)', () => {
    expect(hasActiveJobs([makeJob('canceled')])).toBe(false)
  })

  it('returns false for a mix of done, failed, and canceled', () => {
    expect(hasActiveJobs([makeJob('done'), makeJob('failed'), makeJob('canceled')])).toBe(false)
  })
})

// ── formatElapsed ────────────────────────────────────────────────────────────

describe('formatElapsed', () => {
  it('formats 0 ms as 0:00', () => {
    expect(formatElapsed(0)).toBe('0:00')
  })

  it('formats 5000 ms as 0:05', () => {
    expect(formatElapsed(5000)).toBe('0:05')
  })

  it('formats 65000 ms as 1:05', () => {
    expect(formatElapsed(65000)).toBe('1:05')
  })

  it('formats 125000 ms as 2:05', () => {
    expect(formatElapsed(125000)).toBe('2:05')
  })

  it('pads single-digit seconds with a leading zero', () => {
    expect(formatElapsed(601000)).toBe('10:01')
  })

  it('treats negative ms as 0:00 (clamps)', () => {
    expect(formatElapsed(-5000)).toBe('0:00')
  })
})

// ── formatSyncedAgo ──────────────────────────────────────────────────────────

describe('formatSyncedAgo', () => {
  it('shows seconds when under a minute', () => {
    const now = 1_000_000
    expect(formatSyncedAgo(now, now - 30_000)).toBe('30s ago')
  })

  it('shows 0s ago when just synced', () => {
    const now = 1_000_000
    expect(formatSyncedAgo(now, now)).toBe('0s ago')
  })

  it('shows minutes when over a minute', () => {
    const now = 200_000
    expect(formatSyncedAgo(now, now - 90_000)).toBe('1m ago')
  })

  it('shows 2m ago for 130 seconds', () => {
    const now = 200_000
    expect(formatSyncedAgo(now, now - 130_000)).toBe('2m ago')
  })

  it('clamps negative deltas to 0s ago', () => {
    const now = 1_000_000
    // syncedAt > now (clock skew) → clamp to 0
    expect(formatSyncedAgo(now, now + 5_000)).toBe('0s ago')
  })
})

// ── classifyEvent ────────────────────────────────────────────────────────────

function jobWithId(id: number, status: BaitaiJobView['status']): BaitaiJobView {
  return { ...makeJob(status), id }
}

describe('classifyEvent', () => {
  it('patches in place when the job exists and the status is unchanged (progress tick)', () => {
    const jobs = [jobWithId(1, 'processing'), jobWithId(2, 'pending')]
    const ev: BaitaiEvent = { job_id: 1, status: 'processing', progress: 60 }
    expect(classifyEvent(jobs, ev)).toBe('patch')
  })

  it('refetches on a status transition (pending → processing) to pull the enriched row', () => {
    const jobs = [jobWithId(1, 'pending')]
    expect(classifyEvent(jobs, { job_id: 1, status: 'processing', progress: 0 })).toBe('refetch')
  })

  it('refetches for a job not yet in the list (newly enqueued upload/render)', () => {
    const jobs = [jobWithId(1, 'processing')]
    expect(classifyEvent(jobs, { job_id: 99, status: 'pending', progress: 0 })).toBe('refetch')
  })

  it('refetches when a processing job completes', () => {
    const jobs = [jobWithId(1, 'processing')]
    expect(classifyEvent(jobs, { job_id: 1, status: 'done', progress: 100 })).toBe('refetch')
  })

  it('refetches when a processing job fails', () => {
    const jobs = [jobWithId(1, 'processing')]
    expect(classifyEvent(jobs, { job_id: 1, status: 'failed', progress: 0 })).toBe('refetch')
  })
})
