import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'

// Mock the API client BEFORE importing — both composables wire a
// watcher that queues updateUserPreferences on every change.
vi.mock('@/api/client', () => ({
  getUserPreferences: vi.fn().mockResolvedValue({ preferences: {} }),
  updateUserPreferences: vi.fn().mockResolvedValue({ preferences: {} }),
}))

import { useEditorTheme, syncEditorThemeFromApi } from './useEditorTheme'
import { useAdminTheme } from './useAdminTheme'
import { getUserPreferences, updateUserPreferences } from '@/api/client'

const getUserPreferencesMock = vi.mocked(getUserPreferences)
const updateUserPreferencesMock = vi.mocked(updateUserPreferences)

// happy-dom under Node 26 doesn't expose localStorage as a global.
// Stub it the same way useAdminTheme.test.ts does.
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

beforeEach(() => {
  vi.useFakeTimers()
  vi.stubGlobal('localStorage', makeLocalStorageMock())
  document.documentElement.removeAttribute('data-admin-theme')
  // Reset the singleton override to default so prior tests don't leak.
  mockMatchMedia(false)
  useEditorTheme().setOverride('auto')
  // Drop any setTimeout queued by the reset above so it can't fire
  // during a later advanceTimersByTime and pollute the mock.
  vi.clearAllTimers()
  getUserPreferencesMock.mockReset().mockResolvedValue({ preferences: {} })
  updateUserPreferencesMock.mockReset().mockResolvedValue({ preferences: {} })
})

afterEach(() => {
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
    expect(updateUserPreferencesMock).not.toHaveBeenCalled()
    vi.advanceTimersByTime(500)
    expect(updateUserPreferencesMock).toHaveBeenCalledWith({ 'editor-theme-override': 'dark' })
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
    expect(updateUserPreferencesMock).not.toHaveBeenCalled()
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
