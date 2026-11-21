import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'

vi.mock('@/api/client', () => ({
  getUserPreferences: vi.fn().mockResolvedValue({ preferences: {} }),
  patchUserSettings: vi.fn().mockResolvedValue({ values: {}, restart_required: [] }),
}))

import { useEditorPrefs } from './useEditorPrefs'
import { STORAGE_KEYS } from '@/utils/storage-keys'
import { getUserPreferences, patchUserSettings } from '@/api/client'

const getUserPreferencesMock = vi.mocked(getUserPreferences)
const patchUserSettingsMock = vi.mocked(patchUserSettings)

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
  patchUserSettingsMock.mockReset().mockResolvedValue({ values: {}, restart_required: [] })
})

afterEach(async () => {
  // useEditorPrefs' saveTimer is module-level singleton state (by design —
  // see the module's own top comment) that outlives any single test within
  // this file. A test that calls a setter without ever advancing past the
  // 500ms debounce would otherwise leave a dangling pending timer that the
  // *next* test's load() sees and treats as a real in-flight write. Flush
  // it here — same as letting the debounce fire naturally in production —
  // so every test starts load()'s pending-write guard from a clean slate.
  await vi.runOnlyPendingTimersAsync()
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

    expect(patchUserSettingsMock).not.toHaveBeenCalled()
    vi.advanceTimersByTime(499)
    expect(patchUserSettingsMock).not.toHaveBeenCalled()
    vi.advanceTimersByTime(1)
    expect(patchUserSettingsMock).toHaveBeenCalledTimes(1)
    expect(patchUserSettingsMock.mock.calls[0]![0]).toEqual({ 'word-wrap': '1' })
  })

  it('batches multiple rapid changes into a single API write', () => {
    const { setWordWrap, setFontSize, setVimMode } = useEditorPrefs()
    setWordWrap(true)
    setFontSize(20)
    setVimMode(true)

    vi.advanceTimersByTime(500)
    expect(patchUserSettingsMock).toHaveBeenCalledTimes(1)
    const payload = patchUserSettingsMock.mock.calls[0]![0]
    expect(payload).toEqual({ 'word-wrap': '1', 'font-size': '20', 'vim-mode': '1' })
  })

  it('settles the setter promise only after the backend response', async () => {
    let resolve!: (value: { values: Record<string, unknown>; restart_required: string[] }) => void
    patchUserSettingsMock.mockReturnValueOnce(new Promise(r => { resolve = r }))
    let settled = false

    const saved = useEditorPrefs().setWordWrap(true).then(() => { settled = true })
    await vi.advanceTimersByTimeAsync(500)
    expect(settled).toBe(false)
    resolve({ values: {}, restart_required: [] })
    await saved
    expect(settled).toBe(true)
  })

  it('rolls back the reactive and local value when persistence fails', async () => {
    const log = vi.spyOn(console, 'warn').mockImplementation(() => {})
    const failure = new Error('offline')
    try {
      patchUserSettingsMock.mockRejectedValueOnce(failure)
      const prefs = useEditorPrefs()
      await prefs.load()
      const saved = prefs.setFontSize(20)
      const rejection = expect(saved).rejects.toThrow('offline')

      expect(prefs.fontSize.value).toBe(20)
      await vi.advanceTimersByTimeAsync(500)
      await rejection
      expect(prefs.fontSize.value).toBe(13)
      expect(localStorage.getItem(STORAGE_KEYS.EDITOR_FONTSIZE)).toBeNull()
      expect(log.mock.calls).toEqual([["Failed to save preference:", failure]])
    } finally {
      log.mockRestore()
    }
  })

  it('does not let a superseded failure roll back the newer local value', async () => {
    const prefs = useEditorPrefs()
    await prefs.load()
    const first = prefs.setFontSize(18)
    const second = prefs.setFontSize(20)
    const firstResult = expect(first).rejects.toThrow('changed again before it was saved')

    await vi.advanceTimersByTimeAsync(500)
    await firstResult
    await second
    expect(prefs.fontSize.value).toBe(20)
    expect(localStorage.getItem(STORAGE_KEYS.EDITOR_FONTSIZE)).toBe('20')
  })

  it('rolls a failed same-key batch back to the last confirmed value', async () => {
    const log = vi.spyOn(console, 'warn').mockImplementation(() => {})
    const failure = new Error('offline')
    try {
      patchUserSettingsMock.mockRejectedValueOnce(failure)
      const prefs = useEditorPrefs()
      await prefs.load()
      const first = prefs.setFontSize(18)
      const second = prefs.setFontSize(20)
      const firstResult = expect(first).rejects.toThrow('offline')
      const secondResult = expect(second).rejects.toThrow('offline')

      await vi.advanceTimersByTimeAsync(500)
      await firstResult
      await secondResult
      expect(prefs.fontSize.value).toBe(13)
      expect(localStorage.getItem(STORAGE_KEYS.EDITOR_FONTSIZE)).toBeNull()
      expect(log.mock.calls).toEqual([["Failed to save preference:", failure]])
    } finally {
      log.mockRestore()
    }
  })

  it('advances the confirmed baseline when an older batch succeeds before a newer batch fails', async () => {
    const log = vi.spyOn(console, 'warn').mockImplementation(() => {})
    const failure = new Error('second failed')
    try {
      let resolveFirst!: (value: { values: Record<string, unknown>; restart_required: string[] }) => void
      patchUserSettingsMock
        .mockReturnValueOnce(new Promise(r => { resolveFirst = r }))
        .mockRejectedValueOnce(failure)
      const prefs = useEditorPrefs()
      await prefs.load()
      const first = prefs.setFontSize(18)
      await vi.advanceTimersByTimeAsync(500)
      const second = prefs.setFontSize(20)
      const secondResult = expect(second).rejects.toThrow('second failed')
      await vi.advanceTimersByTimeAsync(500)

      resolveFirst({ values: {}, restart_required: [] })
      await first
      await secondResult
      expect(prefs.fontSize.value).toBe(18)
      expect(localStorage.getItem(STORAGE_KEYS.EDITOR_FONTSIZE)).toBe('18')
      expect(log.mock.calls).toEqual([["Failed to save preference:", failure]])
    } finally {
      log.mockRestore()
    }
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
    expect(patchUserSettingsMock).toHaveBeenCalledTimes(1)
    expect(patchUserSettingsMock.mock.calls[0]![0]).toEqual({ 'font-size': '20' })
  })

  it('load() still applies the API override once the pending write has flushed', async () => {
    const { fontSize, setFontSize, load } = useEditorPrefs()
    const saved = setFontSize(20)
    await vi.advanceTimersByTimeAsync(500)
    await saved
    expect(patchUserSettingsMock).toHaveBeenCalledTimes(1)

    getUserPreferencesMock.mockResolvedValueOnce({ preferences: { 'font-size': '30' } })
    await load()

    expect(fontSize.value).toBe(30) // no write pending now, so the override applies normally
  })

  it('does not apply a stale GET that started before a newer write completed', async () => {
    let resolveGet!: (value: { preferences: Record<string, string> }) => void
    getUserPreferencesMock.mockReturnValueOnce(new Promise(r => { resolveGet = r }))
    const prefs = useEditorPrefs()
    const loading = prefs.load()
    const saved = prefs.setFontSize(20)
    await vi.advanceTimersByTimeAsync(500)
    await saved

    resolveGet({ preferences: { 'font-size': '13', 'word-wrap': '1' } })
    await loading
    expect(prefs.fontSize.value).toBe(20)
    expect(prefs.wordWrap.value).toBe(true)
    expect(localStorage.getItem(STORAGE_KEYS.EDITOR_FONTSIZE)).toBe('20')
  })

  it('keeps a live split preview when a stale GET resolves and saves only on release', async () => {
    let resolveGet!: (value: { preferences: Record<string, string> }) => void
    getUserPreferencesMock.mockReturnValueOnce(new Promise(r => { resolveGet = r }))
    const prefs = useEditorPrefs()
    const loading = prefs.load()

    prefs.previewSplitRatio(60)
    expect(prefs.splitRatio.value).toBe(60)
    expect(localStorage.getItem(STORAGE_KEYS.EDITOR_SPLIT)).toBe('60')
    expect(patchUserSettingsMock).not.toHaveBeenCalled()

    resolveGet({ preferences: { 'split-ratio': '50' } })
    await loading
    expect(prefs.splitRatio.value).toBe(60)
    expect(localStorage.getItem(STORAGE_KEYS.EDITOR_SPLIT)).toBe('60')
    expect(patchUserSettingsMock).not.toHaveBeenCalled()

    const saved = prefs.setSplitRatio(60)
    await vi.advanceTimersByTimeAsync(500)
    await saved
    expect(patchUserSettingsMock).toHaveBeenCalledTimes(1)
    expect(patchUserSettingsMock).toHaveBeenCalledWith({ 'split-ratio': '60' })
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

  it('paste mode defaults to formatted and keeps plain', async () => {
    const prefs = useEditorPrefs()
    await prefs.load()
    expect(prefs.pasteMode.value).toBe('formatted')

    localStorage.setItem('sakka-editor-paste-mode', 'plain')
    await prefs.load()
    expect(prefs.pasteMode.value).toBe('plain')

    localStorage.setItem('sakka-editor-paste-mode', 'bold')
    await prefs.load()
    expect(prefs.pasteMode.value).toBe('formatted')

    const saved = prefs.setPasteMode('plain')
    expect(localStorage.getItem('sakka-editor-paste-mode')).toBe('plain')
    await vi.advanceTimersByTimeAsync(500)
    await saved
    expect(prefs.pasteMode.value).toBe('plain')
    expect(patchUserSettingsMock).toHaveBeenCalledTimes(1)
    expect(patchUserSettingsMock).toHaveBeenCalledWith({ 'paste-mode': 'plain' })
  })
})
