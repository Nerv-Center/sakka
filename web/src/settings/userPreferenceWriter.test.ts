import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('@/api/client', () => ({ patchUserSettings: vi.fn() }))

import { patchUserSettings } from '@/api/client'
import {
  USER_PREFERENCE_DEBOUNCE_MS,
  hasPendingUserPreferences,
  queueUserPreferencePatch,
} from './userPreferenceWriter'

const patchMock = vi.mocked(patchUserSettings)

beforeEach(() => {
  vi.useFakeTimers()
  patchMock.mockReset().mockResolvedValue({ values: {}, restart_required: [] })
})

afterEach(async () => {
  await vi.runOnlyPendingTimersAsync()
  vi.useRealTimers()
})

describe('userPreferenceWriter', () => {
  it('batches only touched keys and resolves after the backend response', async () => {
    let resolve!: (value: { values: Record<string, unknown>; restart_required: string[] }) => void
    patchMock.mockReturnValueOnce(new Promise(r => { resolve = r }))
    let settled = false

    const first = queueUserPreferencePatch('word-wrap', '1').then(() => { settled = true })
    const second = queueUserPreferencePatch('font-size', '18')
    await vi.advanceTimersByTimeAsync(USER_PREFERENCE_DEBOUNCE_MS)

    expect(patchMock).toHaveBeenCalledWith({ 'word-wrap': '1', 'font-size': '18' })
    expect(settled).toBe(false)
    expect(hasPendingUserPreferences(['word-wrap'])).toBe(true)
    resolve({ values: {}, restart_required: [] })
    await Promise.all([first, second])
    expect(settled).toBe(true)
    expect(hasPendingUserPreferences(['word-wrap', 'font-size'])).toBe(false)
  })

  it('rejects a request superseded by a newer value for the same key', async () => {
    const first = queueUserPreferencePatch('split-ratio', '40')
    const second = queueUserPreferencePatch('split-ratio', '60')
    const firstResult = expect(first).rejects.toThrow('changed again before it was saved')
    await vi.advanceTimersByTimeAsync(USER_PREFERENCE_DEBOUNCE_MS)
    await firstResult
    await second
    expect(patchMock).toHaveBeenCalledWith({ 'split-ratio': '60' })
  })

  it('rejects every row promise when the batched patch fails', async () => {
    patchMock.mockRejectedValueOnce(new Error('offline'))
    const first = queueUserPreferencePatch('word-wrap', '1')
    const second = queueUserPreferencePatch('font-size', '18')
    const firstResult = expect(first).rejects.toThrow('offline')
    const secondResult = expect(second).rejects.toThrow('offline')
    await vi.advanceTimersByTimeAsync(USER_PREFERENCE_DEBOUNCE_MS)
    await firstResult
    await secondResult
  })

  it('serializes a newer same-key PATCH behind a slow request', async () => {
    let resolveFirst!: (value: { values: Record<string, unknown>; restart_required: string[] }) => void
    patchMock.mockReturnValueOnce(new Promise(r => { resolveFirst = r }))
    const first = queueUserPreferencePatch('font-size', '18')
    await vi.advanceTimersByTimeAsync(USER_PREFERENCE_DEBOUNCE_MS)
    expect(patchMock).toHaveBeenCalledTimes(1)

    const second = queueUserPreferencePatch('font-size', '20')
    await vi.advanceTimersByTimeAsync(USER_PREFERENCE_DEBOUNCE_MS)
    expect(patchMock).toHaveBeenCalledTimes(1)

    resolveFirst({ values: {}, restart_required: [] })
    await first
    await vi.waitFor(() => expect(patchMock).toHaveBeenCalledTimes(2))
    await second
    expect(patchMock.mock.calls[1]![0]).toEqual({ 'font-size': '20' })
  })
})
