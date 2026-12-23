import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { ref } from 'vue'
import { useLiveBackendAutosave } from './useLiveBackendAutosave'

function makeOpts(overrides: Partial<{
  isLiveMode: boolean
  isDirty: boolean
  saving: boolean
  postStatus: string
  intervalMs: number
}> = {}) {
  return {
    isLiveMode: ref(overrides.isLiveMode ?? true),
    isDirty: ref(overrides.isDirty ?? true),
    saving: ref(overrides.saving ?? false),
    postStatus: ref(overrides.postStatus ?? 'draft'),
    saveDraft: vi.fn(),
    updatePublished: vi.fn(),
    isChoosingTime: vi.fn(() => false),
    intervalMs: ref(overrides.intervalMs ?? 500),
  }
}

describe('useLiveBackendAutosave', () => {
  beforeEach(() => {
    vi.useFakeTimers()
  })

  afterEach(() => {
    vi.useRealTimers()
  })

  it('waits until a new time for a blocked post is complete', () => {
    const opts = makeOpts({ postStatus: 'scheduled' })
    opts.isChoosingTime.mockReturnValue(true)
    useLiveBackendAutosave(opts).schedule()
    vi.advanceTimersByTime(2000)
    expect(opts.updatePublished).not.toHaveBeenCalled()
    opts.isChoosingTime.mockReturnValue(false)
    vi.advanceTimersByTime(500)
    expect(opts.updatePublished).toHaveBeenCalledOnce()
  })

  // ── Happy path ────────────────────────────────────────────────────────

  it('fires saveDraft after the debounce when in live mode + dirty + draft status', () => {
    const opts = makeOpts()
    const { schedule } = useLiveBackendAutosave(opts)

    schedule()
    expect(opts.saveDraft).not.toHaveBeenCalled()  // still pending

    vi.advanceTimersByTime(500)
    expect(opts.saveDraft).toHaveBeenCalledTimes(1)
    expect(opts.updatePublished).not.toHaveBeenCalled()
  })

  it('fires updatePublished when postStatus is published', () => {
    const opts = makeOpts({ postStatus: 'published' })
    const { schedule } = useLiveBackendAutosave(opts)

    schedule()
    vi.advanceTimersByTime(500)

    expect(opts.updatePublished).toHaveBeenCalledTimes(1)
    expect(opts.saveDraft).not.toHaveBeenCalled()
  })

  // ── Debounce semantics ────────────────────────────────────────────────

  it('coalesces rapid schedules into a single fire', () => {
    const opts = makeOpts()
    const { schedule } = useLiveBackendAutosave(opts)

    schedule()
    vi.advanceTimersByTime(100)
    schedule()
    vi.advanceTimersByTime(100)
    schedule()
    vi.advanceTimersByTime(100)
    expect(opts.saveDraft).not.toHaveBeenCalled()

    vi.advanceTimersByTime(500)
    expect(opts.saveDraft).toHaveBeenCalledTimes(1)
  })

  it('cancel() stops a pending fire', () => {
    const opts = makeOpts()
    const { schedule, cancel } = useLiveBackendAutosave(opts)

    schedule()
    vi.advanceTimersByTime(200)
    cancel()
    vi.advanceTimersByTime(1000)

    expect(opts.saveDraft).not.toHaveBeenCalled()
  })

  // ── Gating ────────────────────────────────────────────────────────────

  it('skips fire when not in live mode (blog space)', () => {
    const opts = makeOpts({ isLiveMode: false })
    const { schedule } = useLiveBackendAutosave(opts)

    schedule()
    vi.advanceTimersByTime(500)

    expect(opts.saveDraft).not.toHaveBeenCalled()
    expect(opts.updatePublished).not.toHaveBeenCalled()
  })

  it('skips fire when nothing is dirty', () => {
    const opts = makeOpts({ isDirty: false })
    const { schedule } = useLiveBackendAutosave(opts)

    schedule()
    vi.advanceTimersByTime(500)

    expect(opts.saveDraft).not.toHaveBeenCalled()
  })

  // ── In-flight handling ────────────────────────────────────────────────

  it('reschedules itself when saving is in flight at fire time', () => {
    const opts = makeOpts({ saving: true })
    const { schedule } = useLiveBackendAutosave(opts)

    schedule()
    vi.advanceTimersByTime(500)
    // First fire bailed because saving === true; it re-armed the timer.
    expect(opts.saveDraft).not.toHaveBeenCalled()

    // Now the save completes — the re-armed timer fires after another interval.
    opts.saving.value = false
    vi.advanceTimersByTime(500)
    expect(opts.saveDraft).toHaveBeenCalledTimes(1)
  })

  // ── Reactive intervalMs ───────────────────────────────────────────────

  it('uses the current intervalMs value at schedule() time', () => {
    const opts = makeOpts({ intervalMs: 500 })
    const { schedule } = useLiveBackendAutosave(opts)

    // Caller raises the interval (e.g. the user moved the autosave slider up).
    opts.intervalMs.value = 1200

    schedule()
    vi.advanceTimersByTime(500)
    expect(opts.saveDraft).not.toHaveBeenCalled()

    vi.advanceTimersByTime(700)  // total 1200ms
    expect(opts.saveDraft).toHaveBeenCalledTimes(1)
  })

  // ── Live → blog transition ────────────────────────────────────────────

  it('previously-scheduled fire does not run after switching to blog mode', () => {
    const opts = makeOpts({ isLiveMode: true })
    const { schedule } = useLiveBackendAutosave(opts)

    schedule()
    // User navigates to a blog space mid-debounce.
    opts.isLiveMode.value = false
    vi.advanceTimersByTime(500)

    // The timer still fired, but the gate in fire() bailed because !isLiveMode.
    expect(opts.saveDraft).not.toHaveBeenCalled()
    expect(opts.updatePublished).not.toHaveBeenCalled()
  })
})
