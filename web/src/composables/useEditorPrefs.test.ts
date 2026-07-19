import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'

// Mock the API client BEFORE importing the composable — set() debounces a
// call to updateUserPreferences, and load() calls getUserPreferences.
vi.mock('@/api/client', () => ({
  getUserPreferences: vi.fn().mockResolvedValue({ preferences: {} }),
  updateUserPreferences: vi.fn().mockResolvedValue({ preferences: {} }),
}))

import { useEditorPrefs } from './useEditorPrefs'
import { STORAGE_KEYS } from '@/utils/storage-keys'
import { getUserPreferences, updateUserPreferences } from '@/api/client'

const getUserPreferencesMock = vi.mocked(getUserPreferences)
const updateUserPreferencesMock = vi.mocked(updateUserPreferences)

function makeLocalStorageMock(): Storage {
  const store = new Map<string, string>()
  return {
    getItem: (key: string) => store.get(key) ?? null,
    setItem: (key: string, value: string) => { store.set(key, String(value)) },
    removeItem: (key: string) => { store.delete(key) },
    clear: () => { store.clear() },
    get length() { return store.size },
    key: (index: number) => [...store.keys()][index] ?? null,
  }
}

beforeEach(() => {
  vi.useFakeTimers()
  vi.stubGlobal('localStorage', makeLocalStorageMock())
  getUserPreferencesMock.mockReset().mockResolvedValue({ preferences: {} })
  updateUserPreferencesMock.mockReset().mockResolvedValue({ preferences: {} })
})

afterEach(() => {
  // useEditorPrefs' saveTimer is module-level singleton state (by design —
  // see the module's own top comment) that outlives any single test within
  // this file. A test that calls a setter without ever advancing past the
  // 500ms debounce would otherwise leave a dangling pending timer that the
  // *next* test's load() sees and treats as a real in-flight write. Flush
  // it here — same as letting the debounce fire naturally in production —
  // so every test starts load()'s pending-write guard from a clean slate.
  vi.runOnlyPendingTimers()
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

describe('useEditorPrefs — localStorage-first load', () => {
  it('load() seeds refs from a fresh localStorage snapshot (API empty, local wins)', async () => {
    localStorage.setItem(STORAGE_KEYS.EDITOR_WORDWRAP, '1')
    localStorage.setItem(STORAGE_KEYS.EDITOR_FONTSIZE, '18')
    localStorage.setItem(STORAGE_KEYS.EDITOR_LINE_NUMBERS, '0')
    localStorage.setItem(STORAGE_KEYS.SIDEBAR_SIDE, 'left')

    const { wordWrap, fontSize, lineNumbersOn, outlineSide, load } = useEditorPrefs()
    await load()

    expect(wordWrap.value).toBe(true)
    expect(fontSize.value).toBe(18)
    expect(lineNumbersOn.value).toBe(false)
    expect(outlineSide.value).toBe('left')
  })

  it('defaults line-numbers to on when nothing is stored (missing key, not "0")', async () => {
    const { lineNumbersOn, load } = useEditorPrefs()
    await load()
    expect(lineNumbersOn.value).toBe(true)
  })

  it('stores word-wrap as the string "1"/"0", mirroring the e2e persisted contract', async () => {
    const { setWordWrap } = useEditorPrefs()
    setWordWrap(true)
    expect(localStorage.getItem(STORAGE_KEYS.EDITOR_WORDWRAP)).toBe('1')
    setWordWrap(false)
    expect(localStorage.getItem(STORAGE_KEYS.EDITOR_WORDWRAP)).toBe('0')
  })
})

describe('useEditorPrefs — set() persistence', () => {
  it('writes localStorage immediately', () => {
    const { setFontSize } = useEditorPrefs()
    setFontSize(16)
    expect(localStorage.getItem(STORAGE_KEYS.EDITOR_FONTSIZE)).toBe('16')
  })

  it('debounces the API save by 500ms', () => {
    const { setWordWrap } = useEditorPrefs()
    setWordWrap(true)

    expect(updateUserPreferencesMock).not.toHaveBeenCalled()
    vi.advanceTimersByTime(499)
    expect(updateUserPreferencesMock).not.toHaveBeenCalled()
    vi.advanceTimersByTime(1)
    expect(updateUserPreferencesMock).toHaveBeenCalledTimes(1)
    expect(updateUserPreferencesMock.mock.calls[0]![0]).toMatchObject({ 'word-wrap': '1' })
  })

  it('batches multiple rapid changes into a single API write', () => {
    const { setWordWrap, setFontSize, setVimMode } = useEditorPrefs()
    setWordWrap(true)
    setFontSize(20)
    setVimMode(true)

    vi.advanceTimersByTime(500)
    expect(updateUserPreferencesMock).toHaveBeenCalledTimes(1)
    const payload = updateUserPreferencesMock.mock.calls[0]![0]
    expect(payload).toMatchObject({ 'word-wrap': '1', 'font-size': '20', 'vim-mode': '1' })
  })

  it('notifies onChange subscribers synchronously', () => {
    const { setWordWrap, onChange } = useEditorPrefs()
    const cb = vi.fn()
    const unsubscribe = onChange(cb)

    setWordWrap(true)
    expect(cb).toHaveBeenCalledTimes(1)

    unsubscribe()
    setWordWrap(false)
    expect(cb).toHaveBeenCalledTimes(1) // no further calls after unsubscribe
  })

  it('clamps font size to the 10-24 range', () => {
    const { fontSize, setFontSize } = useEditorPrefs()
    setFontSize(99)
    expect(fontSize.value).toBe(24)
    setFontSize(1)
    expect(fontSize.value).toBe(10)
  })

  it('clamps split ratio to the 15-85 range', () => {
    const { splitRatio, setSplitRatio } = useEditorPrefs()
    setSplitRatio(5)
    expect(splitRatio.value).toBe(15)
    setSplitRatio(200)
    expect(splitRatio.value).toBe(85)
  })
})

describe('useEditorPrefs — load() API override', () => {
  it('API-authoritative values override localStorage and sync back to it', async () => {
    localStorage.setItem(STORAGE_KEYS.EDITOR_WORDWRAP, '0')
    getUserPreferencesMock.mockResolvedValueOnce({
      preferences: { 'word-wrap': '1', 'font-size': '22' },
    })

    const { wordWrap, fontSize, load } = useEditorPrefs()
    await load()

    expect(wordWrap.value).toBe(true)
    expect(fontSize.value).toBe(22)
    expect(localStorage.getItem(STORAGE_KEYS.EDITOR_WORDWRAP)).toBe('1')
    expect(localStorage.getItem(STORAGE_KEYS.EDITOR_FONTSIZE)).toBe('22')
  })

  it('notifies onChange subscribers when the API returns overriding values', async () => {
    getUserPreferencesMock.mockResolvedValueOnce({ preferences: { 'word-wrap': '1' } })
    const { onChange, load } = useEditorPrefs()
    const cb = vi.fn()
    onChange(cb)

    await load()
    expect(cb).toHaveBeenCalled()
  })

  it('leaves localStorage-seeded values in place when the API returns nothing', async () => {
    localStorage.setItem(STORAGE_KEYS.EDITOR_TAB_SIZE, '8')
    getUserPreferencesMock.mockResolvedValueOnce({ preferences: {} })

    const { tabSize, load } = useEditorPrefs()
    await load()

    expect(tabSize.value).toBe(8)
  })

  it('silently no-ops on API failure (network / 401), keeping local values', async () => {
    localStorage.setItem(STORAGE_KEYS.EDITOR_WORDWRAP, '1')
    getUserPreferencesMock.mockRejectedValueOnce(new Error('401'))

    const { wordWrap, load } = useEditorPrefs()
    await expect(load()).resolves.toBeUndefined()
    expect(wordWrap.value).toBe(true)
  })
})

describe('useEditorPrefs — load() does not clobber a pending debounced write', () => {
  it('set() then an immediate load() keeps the pending local edit, which still gets PATCHed', async () => {
    // Simulates reopening the popover inside the 500ms debounce window:
    // the API still reflects pre-edit server state.
    getUserPreferencesMock.mockResolvedValueOnce({ preferences: { 'font-size': '13' } })

    const { fontSize, setFontSize, load } = useEditorPrefs()
    setFontSize(20) // schedules the debounced PATCH; saveTimer is now pending
    await load()

    // The stale API response did not clobber the pending local edit, in
    // either the reactive ref or localStorage.
    expect(fontSize.value).toBe(20)
    expect(localStorage.getItem(STORAGE_KEYS.EDITOR_FONTSIZE)).toBe('20')

    // The originally scheduled debounced write still fires, carrying the
    // real (fresh) local value rather than the stale one load() saw.
    vi.advanceTimersByTime(500)
    expect(updateUserPreferencesMock).toHaveBeenCalledTimes(1)
    expect(updateUserPreferencesMock.mock.calls[0]![0]).toMatchObject({ 'font-size': '20' })
  })

  it('load() still applies the API override once the pending write has flushed', async () => {
    const { fontSize, setFontSize, load } = useEditorPrefs()
    setFontSize(20)
    vi.advanceTimersByTime(500) // flush the debounced write — saveTimer resets to null
    expect(updateUserPreferencesMock).toHaveBeenCalledTimes(1)

    getUserPreferencesMock.mockResolvedValueOnce({ preferences: { 'font-size': '30' } })
    await load()

    expect(fontSize.value).toBe(30) // no write pending now, so the override applies normally
  })
})

describe('useEditorPrefs — typed setters', () => {
  it('setOutlineSide / setOutlinePlacement / setPreviewLayout persist their raw string values', () => {
    const { setOutlineSide, setOutlinePlacement, setPreviewLayout } = useEditorPrefs()
    setOutlineSide('left')
    setOutlinePlacement('floating')
    setPreviewLayout('tab')
    expect(localStorage.getItem(STORAGE_KEYS.SIDEBAR_SIDE)).toBe('left')
    expect(localStorage.getItem(STORAGE_KEYS.SIDEBAR_MODE)).toBe('floating')
    expect(localStorage.getItem(STORAGE_KEYS.EDITOR_PREVIEW_LAYOUT)).toBe('tab')
  })

  it('boolean setters persist "1"/"0", not JS booleans', () => {
    const { setLineNumbersOn, setShowWhitespace, setTabMovesFocus, setSpellCheck, setSplitLocked } = useEditorPrefs()
    setLineNumbersOn(false)
    setShowWhitespace(true)
    setTabMovesFocus(true)
    setSpellCheck(true)
    setSplitLocked(true)
    expect(localStorage.getItem(STORAGE_KEYS.EDITOR_LINE_NUMBERS)).toBe('0')
    expect(localStorage.getItem(STORAGE_KEYS.EDITOR_SHOW_WHITESPACE)).toBe('1')
    expect(localStorage.getItem(STORAGE_KEYS.EDITOR_TAB_MOVES_FOCUS)).toBe('1')
    expect(localStorage.getItem(STORAGE_KEYS.EDITOR_SPELL_CHECK)).toBe('1')
    expect(localStorage.getItem(STORAGE_KEYS.EDITOR_SPLIT_LOCKED)).toBe('1')
  })

  it('setTabSize / setAutosaveInterval persist numeric strings', () => {
    const { setTabSize, setAutosaveInterval } = useEditorPrefs()
    setTabSize(8)
    setAutosaveInterval(5000)
    expect(localStorage.getItem(STORAGE_KEYS.EDITOR_TAB_SIZE)).toBe('8')
    expect(localStorage.getItem(STORAGE_KEYS.EDITOR_AUTOSAVE_INTERVAL)).toBe('5000')
  })
})
