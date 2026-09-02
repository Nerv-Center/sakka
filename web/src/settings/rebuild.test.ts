import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
vi.mock('@/api/client', () => ({ triggerBuild: vi.fn(async () => ({})) }))
import { triggerBuild } from '@/api/client'
import { scheduleRebuild, REBUILD_DEBOUNCE_MS } from './rebuild'

beforeEach(() => { vi.useFakeTimers(); vi.mocked(triggerBuild).mockClear() })
afterEach(() => { vi.useRealTimers() })

describe('scheduleRebuild', () => {
  it('collapses a burst into one build after the debounce', async () => {
    scheduleRebuild(); scheduleRebuild(); scheduleRebuild()
    expect(triggerBuild).not.toHaveBeenCalled()
    await vi.advanceTimersByTimeAsync(REBUILD_DEBOUNCE_MS)
    expect(triggerBuild).toHaveBeenCalledTimes(1)
  })
  it('a call after the build schedules another', async () => {
    scheduleRebuild(); await vi.advanceTimersByTimeAsync(REBUILD_DEBOUNCE_MS)
    scheduleRebuild(); await vi.advanceTimersByTimeAsync(REBUILD_DEBOUNCE_MS)
    expect(triggerBuild).toHaveBeenCalledTimes(2)
  })
})
