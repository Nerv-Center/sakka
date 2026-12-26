import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { createAutomaticSave } from './automatic-save'
import type { AppliedTransaction } from '../../editor/visual/document-types'
import type { SaveResult } from '../../editor/visual/save-flight'
import { deferred } from './test-fixtures'

const saved = { kind: 'saved' } as SaveResult
const unknown: SaveResult = { kind: 'failed', saved: 'unknown', code: 'transport' }
const refused: SaveResult = { kind: 'failed', saved: false, code: 'rejected' }

function fixture(options: { ready?: () => boolean; pending?: () => boolean; save?: () => Promise<SaveResult | undefined>; retry?: () => Promise<SaveResult | undefined> } = {}) {
  const listeners = new Set<(change: AppliedTransaction) => void>()
  const session = { subscribe(listener: (change: AppliedTransaction) => void) { listeners.add(listener); return () => { listeners.delete(listener) } } }
  const save = vi.fn(options.save ?? (async () => saved)), retry = vi.fn(options.retry ?? (async () => saved))
  const automatic = createAutomaticSave({ session, ready: options.ready ?? (() => true), pending: options.pending ?? (() => false), save, retry })
  const change = () => listeners.forEach(listener => listener({} as AppliedTransaction))
  return { automatic, change, save, retry, listeners }
}

beforeEach(() => { vi.useFakeTimers() })
afterEach(() => { vi.useRealTimers() })

it('saves 3 s after the last change', async () => {
  const { automatic, change, save } = fixture()
  change()
  await vi.advanceTimersByTimeAsync(2_000)
  change()
  await vi.advanceTimersByTimeAsync(2_999)
  expect(save).not.toHaveBeenCalled()
  await vi.advanceTimersByTimeAsync(1)
  expect(save).toHaveBeenCalledTimes(1)
  await vi.advanceTimersByTimeAsync(60_000)
  expect(save).toHaveBeenCalledTimes(1)
  automatic.dispose()
})

it('saves at least every 30 s while changes keep coming', async () => {
  const { automatic, change, save } = fixture()
  const calls: number[] = []
  save.mockImplementation(async () => { calls.push(Date.now() - start); return saved })
  const start = Date.now()
  change()
  for (let second = 1; second <= 35; second++) { await vi.advanceTimersByTimeAsync(1_000); change() }
  expect(calls).toEqual([30_000])
  automatic.dispose()
})

it('waits for a title before the first save of a new post', async () => {
  let title = ''
  const { automatic, change, save } = fixture({ ready: () => !!title.trim() })
  change()
  await vi.advanceTimersByTimeAsync(40_000)
  expect(save).not.toHaveBeenCalled()
  title = 'Trip notes'; change()
  await vi.advanceTimersByTimeAsync(3_000)
  expect(save).toHaveBeenCalledTimes(1)
  automatic.dispose()
})

it('retries a save that got no response after 10 s, 30 s and then every 60 s', async () => {
  let pending = false
  const { automatic, change, save, retry } = fixture({ pending: () => pending, save: async () => { pending = true; return unknown }, retry: async () => unknown })
  change()
  await vi.advanceTimersByTimeAsync(3_000)
  expect(save).toHaveBeenCalledTimes(1)
  await vi.advanceTimersByTimeAsync(9_999)
  expect(retry).toHaveBeenCalledTimes(0)
  await vi.advanceTimersByTimeAsync(1)
  expect(retry).toHaveBeenCalledTimes(1)
  await vi.advanceTimersByTimeAsync(29_999)
  expect(retry).toHaveBeenCalledTimes(1)
  await vi.advanceTimersByTimeAsync(1)
  expect(retry).toHaveBeenCalledTimes(2)
  await vi.advanceTimersByTimeAsync(60_000)
  expect(retry).toHaveBeenCalledTimes(3)
  await vi.advanceTimersByTimeAsync(60_000)
  expect(retry).toHaveBeenCalledTimes(4)
  retry.mockImplementation(async () => { pending = false; return saved })
  await vi.advanceTimersByTimeAsync(60_000)
  expect(retry).toHaveBeenCalledTimes(5)
  await vi.advanceTimersByTimeAsync(10 * 60_000)
  expect(retry).toHaveBeenCalledTimes(5)
  expect(save).toHaveBeenCalledTimes(1)
  automatic.dispose()
})

it('an unanswered save is retried with the same request id before newer text is sent', async () => {
  let pending = false
  const { automatic, change, save, retry } = fixture({ pending: () => pending, save: async () => { pending = true; return unknown }, retry: async () => unknown })
  change()
  await vi.advanceTimersByTimeAsync(3_000)
  change()
  await vi.advanceTimersByTimeAsync(3_000)
  expect(save).toHaveBeenCalledTimes(1)
  expect(retry).toHaveBeenCalledTimes(1)
  automatic.dispose()
})

it('saves text typed after an unanswered save once its retry succeeds', async () => {
  let pending = false
  const { automatic, change, save, retry } = fixture({ pending: () => pending, save: async () => { pending = true; return unknown }, retry: async () => { pending = false; return saved } })
  change()
  await vi.advanceTimersByTimeAsync(3_000)
  expect(save).toHaveBeenCalledTimes(1)
  await vi.advanceTimersByTimeAsync(2_000)
  change()
  await vi.advanceTimersByTimeAsync(3_000)
  expect(retry).toHaveBeenCalledTimes(1)
  save.mockImplementation(async () => saved)
  await vi.advanceTimersByTimeAsync(2_999)
  expect(save).toHaveBeenCalledTimes(1)
  await vi.advanceTimersByTimeAsync(1)
  expect(save).toHaveBeenCalledTimes(2)
  await vi.advanceTimersByTimeAsync(10 * 60_000)
  expect(save).toHaveBeenCalledTimes(2)
  expect(retry).toHaveBeenCalledTimes(1)
  automatic.dispose()
})

it('a success the host reports restarts the retry delays from 10 s', async () => {
  let pending = false
  const { automatic, change, save, retry } = fixture({ pending: () => pending, save: async () => { pending = true; return unknown }, retry: async () => unknown })
  change()
  await vi.advanceTimersByTimeAsync(3_000)
  await vi.advanceTimersByTimeAsync(10_000)
  expect(retry).toHaveBeenCalledTimes(1)
  // Save draft confirmed the pending save; the 30 s retry is no longer due.
  pending = false; automatic.saveSucceeded()
  await vi.advanceTimersByTimeAsync(60_000)
  expect(retry).toHaveBeenCalledTimes(1)
  change()
  await vi.advanceTimersByTimeAsync(3_000)
  expect(save).toHaveBeenCalledTimes(2)
  await vi.advanceTimersByTimeAsync(9_999)
  expect(retry).toHaveBeenCalledTimes(1)
  await vi.advanceTimersByTimeAsync(1)
  expect(retry).toHaveBeenCalledTimes(2)
  automatic.dispose()
})

it('does not repeat a save the server refused until the next change', async () => {
  const { automatic, change, save } = fixture({ save: async () => refused })
  change()
  await vi.advanceTimersByTimeAsync(5 * 60_000)
  expect(save).toHaveBeenCalledTimes(1)
  change()
  await vi.advanceTimersByTimeAsync(3_000)
  expect(save).toHaveBeenCalledTimes(2)
  automatic.dispose()
})

it('keeps a change waiting after the session ended, and saves it on resume', async () => {
  let signedIn = true
  const signedOut: SaveResult = { kind: 'failed', saved: false, code: 'signed_out' }
  const { automatic, change, save } = fixture({ ready: () => signedIn, save: async () => save.mock.calls.length === 1 ? (signedIn = false, signedOut) : saved })
  change()
  await vi.advanceTimersByTimeAsync(3_000)
  expect(save).toHaveBeenCalledTimes(1)
  await vi.advanceTimersByTimeAsync(5 * 60_000)
  expect(save).toHaveBeenCalledTimes(1)
  signedIn = true; automatic.resume()
  await vi.advanceTimersByTimeAsync(3_000)
  expect(save).toHaveBeenCalledTimes(2)
  automatic.dispose()
})

it('waits while a move, publish or restore runs', async () => {
  let ready = false
  const { automatic, change, save } = fixture({ ready: () => ready })
  change()
  await vi.advanceTimersByTimeAsync(3_000)
  expect(save).not.toHaveBeenCalled()
  ready = true; automatic.resume()
  await vi.advanceTimersByTimeAsync(2_999)
  expect(save).not.toHaveBeenCalled()
  await vi.advanceTimersByTimeAsync(1)
  expect(save).toHaveBeenCalledTimes(1)
  automatic.resume()
  await vi.advanceTimersByTimeAsync(60_000)
  expect(save).toHaveBeenCalledTimes(1)
  automatic.dispose()
})

it('saves a change made during a slow save once that save is answered', async () => {
  const reply = deferred<SaveResult | undefined>()
  const { automatic, change, save } = fixture({ save: () => reply.promise })
  change()
  await vi.advanceTimersByTimeAsync(3_000)
  change()
  await vi.advanceTimersByTimeAsync(10_000)
  expect(save).toHaveBeenCalledTimes(1)
  save.mockImplementation(async () => saved)
  reply.resolve(saved)
  await vi.advanceTimersByTimeAsync(2_999)
  expect(save).toHaveBeenCalledTimes(1)
  await vi.advanceTimersByTimeAsync(1)
  expect(save).toHaveBeenCalledTimes(2)
  automatic.dispose()
})

it('flush saves at once and resolves after the save', async () => {
  const reply = deferred<SaveResult | undefined>()
  const { automatic, change, save } = fixture({ save: () => reply.promise })
  change()
  let flushed = false
  const flushing = automatic.flush().then(() => { flushed = true })
  await vi.advanceTimersByTimeAsync(0)
  expect(save).toHaveBeenCalledTimes(1)
  expect(flushed).toBe(false)
  reply.resolve(saved); await flushing
  expect(flushed).toBe(true)
  await vi.advanceTimersByTimeAsync(60_000)
  expect(save).toHaveBeenCalledTimes(1)
  automatic.dispose()
})

it('a flush that the host cannot send yet goes out after resume', async () => {
  let ready = false
  const { automatic, save } = fixture({ ready: () => ready })
  await automatic.flush()
  expect(save).not.toHaveBeenCalled()
  ready = true; automatic.resume()
  await vi.advanceTimersByTimeAsync(3_000)
  expect(save).toHaveBeenCalledTimes(1)
  automatic.dispose()
})

it('flush sends at once when the host asks, even with no change waiting', async () => {
  const { automatic, change, save } = fixture({ save: async () => save.mock.calls.length === 1 ? refused : saved })
  change()
  await vi.advanceTimersByTimeAsync(3_000)
  expect(save).toHaveBeenCalledTimes(1)
  await automatic.flush()
  expect(save).toHaveBeenCalledTimes(2)
  automatic.dispose()
})

it('stops listening and sends nothing after dispose', async () => {
  const { automatic, change, save, listeners } = fixture()
  change()
  automatic.dispose()
  expect(listeners.size).toBe(0)
  await vi.advanceTimersByTimeAsync(60_000)
  expect(save).not.toHaveBeenCalled()
})

it('saves text typed during a save without an answer once the host has confirmed that save', async () => {
  let pending = false
  const first = deferred<SaveResult>()
  const { automatic, change, save } = fixture({ pending: () => pending, save: () => first.promise })
  change()
  await vi.advanceTimersByTimeAsync(3_000)
  change()
  await vi.advanceTimersByTimeAsync(3_000)
  pending = true; first.resolve(unknown)
  await vi.advanceTimersByTimeAsync(1_000)
  save.mockImplementation(async () => saved)
  pending = false; automatic.saveSucceeded()
  await vi.advanceTimersByTimeAsync(3_000)
  expect(save).toHaveBeenCalledTimes(2)
  await vi.advanceTimersByTimeAsync(120_000)
  expect(save).toHaveBeenCalledTimes(2)
  automatic.dispose()
})
