import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { useBaitaiQueue } from './useBaitaiQueue'
import { listBaitaiJobs } from '@/api/client'

vi.mock('@/api/client', () => ({ listBaitaiJobs: vi.fn() }))
class FakeEvents {
  static readonly CLOSED = 2
  static current: FakeEvents
  readyState = 0
  onopen?: () => void
  onerror?: () => void
  onmessage?: (e: { data: string }) => void
  close = vi.fn()
  constructor() { FakeEvents.current = this }
}
let wrapper: ReturnType<typeof mount>
let queue: ReturnType<typeof useBaitaiQueue>
beforeEach(() => {
  vi.useFakeTimers()
  vi.stubGlobal('EventSource', FakeEvents)
  vi.mocked(listBaitaiJobs).mockReset().mockResolvedValue({ jobs: [], encoder_online: true })
  wrapper = mount({ setup() { queue = useBaitaiQueue(); return () => null } })
})
afterEach(() => { wrapper.unmount(); vi.useRealTimers(); vi.unstubAllGlobals() })

describe('queue reconciliation', () => {
  it('refreshes worker availability even with an idle, connected event stream', async () => {
    await queue.initialLoad()
    FakeEvents.current.onopen?.()
    vi.mocked(listBaitaiJobs).mockResolvedValue({ jobs: [], encoder_online: false })
    await vi.advanceTimersByTimeAsync(60_000)
    expect(listBaitaiJobs).toHaveBeenCalledTimes(2)
    expect(queue.encoderOnline.value).toBe(false)
  })
  it('coalesces overlapping refreshes', async () => {
    let resolve!: (value: { jobs: []; encoder_online: boolean }) => void
    vi.mocked(listBaitaiJobs).mockReturnValue(new Promise(r => { resolve = r }))
    const first = queue.refresh()
    const second = queue.refresh()
    expect(listBaitaiJobs).toHaveBeenCalledTimes(1)
    resolve({ jobs: [], encoder_online: false })
    await Promise.all([first, second])
  })
  it('polls while disconnected and stops after unmount', async () => {
    await queue.initialLoad()
    FakeEvents.current.onerror?.()
    await vi.advanceTimersByTimeAsync(15_000)
    expect(listBaitaiJobs).toHaveBeenCalledTimes(2)
    wrapper.unmount()
    await vi.advanceTimersByTimeAsync(60_000)
    expect(listBaitaiJobs).toHaveBeenCalledTimes(2)
    expect(FakeEvents.current.close).toHaveBeenCalledOnce()
  })
  it('opens a new event stream after the browser gave up on the last one', async () => {
    await queue.initialLoad()
    const refused = FakeEvents.current
    refused.readyState = FakeEvents.CLOSED
    refused.onerror?.()
    await vi.advanceTimersByTimeAsync(15_000)
    expect(FakeEvents.current).not.toBe(refused)
    FakeEvents.current.onopen?.()
    expect(queue.connected.value).toBe(true)
  })
  it('fetches the queue again when a lost event stream is back', async () => {
    await queue.initialLoad()
    FakeEvents.current.onopen?.()
    FakeEvents.current.onerror?.()
    let fail!: (error: Error) => void
    vi.mocked(listBaitaiJobs).mockReturnValueOnce(new Promise((_, reject) => { fail = reject }))
    await vi.advanceTimersByTimeAsync(15_000)
    FakeEvents.current.onopen?.()
    fail(new Error('Bad gateway'))
    await flushPromises()
    expect(listBaitaiJobs).toHaveBeenCalledTimes(3)
    expect(queue.error.value).toBe('')
  })
  it('leaves a lost connection to the browser, which opens it again', async () => {
    await queue.initialLoad()
    const lost = FakeEvents.current
    lost.onerror?.()
    await vi.advanceTimersByTimeAsync(15_000)
    expect(FakeEvents.current).toBe(lost)
  })
  it('does not open a connection after unmount during initial load', async () => {
    let resolve!: (value: { jobs: []; encoder_online: boolean }) => void
    vi.mocked(listBaitaiJobs).mockReturnValue(new Promise(r => { resolve = r }))
    const load = queue.initialLoad()
    wrapper.unmount()
    resolve({ jobs: [], encoder_online: true })
    await load
    await flushPromises()
    expect(vi.getTimerCount()).toBe(0)
    expect(queue.encoderOnline.value).toBe(false)
  })
})

it('reconciles a transition received during an older queue fetch', async () => {
  await queue.initialLoad()
  FakeEvents.current.onopen?.()
  let resolve!: (value: { jobs: []; encoder_online: boolean }) => void
  vi.mocked(listBaitaiJobs).mockReturnValueOnce(new Promise(r => { resolve = r }))
  const refresh = queue.refresh()
  FakeEvents.current.onmessage?.({ data: JSON.stringify({ job_id: 99, status: 'done', progress: 100 }) })
  await vi.advanceTimersByTimeAsync(250)
  resolve({ jobs: [], encoder_online: false })
  await refresh
  await flushPromises()
  expect(listBaitaiJobs).toHaveBeenCalledTimes(3)
})

it('keeps fallback checks running through repeated browser reconnect failures', async () => {
  await queue.initialLoad()
  for (let attempt = 0; attempt < 5; attempt++) {
    FakeEvents.current.onerror?.()
    await vi.advanceTimersByTimeAsync(3_000)
  }
  expect(listBaitaiJobs).toHaveBeenCalledTimes(2)
})
