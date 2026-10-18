import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'

// Mock the API client BEFORE importing — both composables wire a
// watcher that queues updateUserPreferences on every change.
vi.mock('@/api/client', () => ({
  getUserPreferences: vi.fn().mockResolvedValue({ preferences: {} }),
  patchUserSettings: vi.fn().mockResolvedValue({ values: {}, restart_required: [] }),
}))

import { useEditorTheme, syncEditorThemeFromApi } from './useEditorTheme'
import { useAdminTheme } from './useAdminTheme'
import { getUserPreferences, patchUserSettings } from '@/api/client'

const getUserPreferencesMock = vi.mocked(getUserPreferences)
const patchUserSettingsMock = vi.mocked(patchUserSettings)

function makeLocalStorageMock() {
  const store = new Map<string, string>()
  return {
    getItem: (k: string) => store.get(k) ?? null,
    setItem: (k: string, v: string) => { store.set(k, v) },
    removeItem: (k: string) => { store.delete(k) },
    clear: () => store.clear(),
    key: (i: number) => Array.from(store.keys())[i] ?? null,
    get length() { return store.size },
  }
}

const mockMatchMedia = (matches: boolean) => {
  const mql = {
    matches,
    media: '(prefers-color-scheme: dark)',
    addEventListener: () => {},
    removeEventListener: () => {},
    dispatchEvent: () => true,
  }
  vi.stubGlobal('matchMedia', vi.fn().mockReturnValue(mql))
}

beforeEach(async () => {
  vi.useFakeTimers()
  vi.stubGlobal('localStorage', makeLocalStorageMock())
  document.documentElement.removeAttribute('data-admin-theme')
  // Reset the singleton override to default so prior tests don't leak.
  mockMatchMedia(false)
  getUserPreferencesMock.mockReset().mockResolvedValue({ preferences: {} })
  patchUserSettingsMock.mockReset().mockResolvedValue({ values: {}, restart_required: [] })
  const reset = useEditorTheme().setOverride('auto')
  await vi.advanceTimersByTimeAsync(500)
  await reset
  patchUserSettingsMock.mockClear()
})

afterEach(async () => {
  await vi.runOnlyPendingTimersAsync()
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

describe('useEditorTheme', () => {
  it('defaults to override=auto when no preference saved', () => {
    mockMatchMedia(false)
    const { override } = useEditorTheme()
    expect(override.value).toBe('auto')
  })

  it('editorMode follows admin resolvedMode when override is auto', () => {
    mockMatchMedia(true) // OS prefers dark
    const { setMode } = useAdminTheme()
    setMode('auto')
    const { editorMode, setOverride } = useEditorTheme()
    setOverride('auto')
    expect(editorMode.value).toBe('dark')
  })

  it('editorMode is light when override=light, even if admin is dark', () => {
    mockMatchMedia(false)
    const { setMode } = useAdminTheme()
    setMode('dark')
    const { editorMode, setOverride } = useEditorTheme()
    setOverride('light')
    expect(editorMode.value).toBe('light')
  })

  it('editorMode is dark when override=dark, even if admin is light', () => {
    mockMatchMedia(false)
    const { setMode } = useAdminTheme()
    setMode('light')
    const { editorMode, setOverride } = useEditorTheme()
    setOverride('dark')
    expect(editorMode.value).toBe('dark')
  })

  it('setOverride persists to localStorage', () => {
    mockMatchMedia(false)
    const { setOverride } = useEditorTheme()
    setOverride('dark')
    expect(localStorage.getItem('editor-theme-override')).toBe('dark')
  })
})

describe('useEditorTheme — backend persistence', () => {
  it('debounces an API write when the override changes', () => {
    mockMatchMedia(false)
    const { setOverride } = useEditorTheme()
    setOverride('dark')
    expect(patchUserSettingsMock).not.toHaveBeenCalled()
    vi.advanceTimersByTime(500)
    expect(patchUserSettingsMock).toHaveBeenCalledWith({ 'editor-theme-override': 'dark' })
  })

  it('returns the backend promise and rolls back a failed override', async () => {
    const log = vi.spyOn(console, 'warn').mockImplementation(() => {})
    const failure = new Error('offline')
    try {
      patchUserSettingsMock.mockRejectedValueOnce(failure)
      const { override, setOverride } = useEditorTheme()
      const saved = setOverride('dark')
      const rejection = expect(saved).rejects.toThrow('offline')
      expect(override.value).toBe('dark')

      await vi.advanceTimersByTimeAsync(500)
      await rejection
      expect(override.value).toBe('auto')
      expect(localStorage.getItem('editor-theme-override')).toBe('auto')
      expect(log.mock.calls).toEqual([["[useEditorTheme] failed to save preference:", failure]])
    } finally {
      log.mockRestore()
    }
  })

  it('rolls a failed rapid same-key batch back to the confirmed override', async () => {
    const log = vi.spyOn(console, 'warn').mockImplementation(() => {})
    const failure = new Error('offline')
    try {
      patchUserSettingsMock.mockRejectedValueOnce(failure)
      const { override, setOverride } = useEditorTheme()
      const first = setOverride('dark')
      const second = setOverride('light')
      const firstResult = expect(first).rejects.toThrow('offline')
      const secondResult = expect(second).rejects.toThrow('offline')

      await vi.advanceTimersByTimeAsync(500)
      await firstResult
      await secondResult
      expect(override.value).toBe('auto')
      expect(localStorage.getItem('editor-theme-override')).toBe('auto')
      expect(log.mock.calls).toEqual([["[useEditorTheme] failed to save preference:", failure]])
    } finally {
      log.mockRestore()
    }
  })

  it('syncEditorThemeFromApi applies a remote override to state + localStorage', async () => {
    mockMatchMedia(false)
    getUserPreferencesMock.mockResolvedValueOnce({
      preferences: { 'editor-theme-override': 'light' },
    })
    const { override } = useEditorTheme()
    await syncEditorThemeFromApi()
    expect(override.value).toBe('light')
    expect(localStorage.getItem('editor-theme-override')).toBe('light')
  })

  it('syncEditorThemeFromApi does NOT re-write the value back to the API', async () => {
    mockMatchMedia(false)
    getUserPreferencesMock.mockResolvedValueOnce({
      preferences: { 'editor-theme-override': 'dark' },
    })
    useEditorTheme()
    await syncEditorThemeFromApi()
    vi.advanceTimersByTime(500)
    expect(patchUserSettingsMock).not.toHaveBeenCalled()
  })

  it('does not replace a newer pending override with a stale sync response', async () => {
    getUserPreferencesMock.mockResolvedValueOnce({
      preferences: { 'editor-theme-override': 'light' },
    })
    const { override, setOverride } = useEditorTheme()
    const saved = setOverride('dark')

    await syncEditorThemeFromApi()
    expect(override.value).toBe('dark')
    await vi.advanceTimersByTimeAsync(500)
    await saved
  })

  it('does not apply a stale override GET after the newer write has completed', async () => {
    let resolveGet!: (value: { preferences: Record<string, string> }) => void
    getUserPreferencesMock.mockReturnValueOnce(new Promise(r => { resolveGet = r }))
    const { override, setOverride } = useEditorTheme()
    const loading = syncEditorThemeFromApi()
    const saved = setOverride('dark')
    await vi.advanceTimersByTimeAsync(500)
    await saved

    resolveGet({ preferences: { 'editor-theme-override': 'light' } })
    await loading
    expect(override.value).toBe('dark')
    expect(localStorage.getItem('editor-theme-override')).toBe('dark')
  })

  it('syncEditorThemeFromApi silently no-ops on 401 / network error', async () => {
    mockMatchMedia(false)
    getUserPreferencesMock.mockRejectedValueOnce(new Error('401'))
    const { override } = useEditorTheme()
    const before = override.value
    await expect(syncEditorThemeFromApi()).resolves.toBeUndefined()
    expect(override.value).toBe(before)
  })

  it('syncEditorThemeFromApi ignores invalid override values', async () => {
    mockMatchMedia(false)
    getUserPreferencesMock.mockResolvedValueOnce({
      preferences: { 'editor-theme-override': 'bogus' },
    })
    const { override } = useEditorTheme()
    const before = override.value
    await syncEditorThemeFromApi()
    expect(override.value).toBe(before)
  })
})
