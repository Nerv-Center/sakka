// web/src/composables/useAdminTheme.test.ts
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'

// Mock the API client BEFORE importing the composable so the module-level
// watcher (which calls updateUserPreferences on every change) doesn't hit
// the real network in tests.
vi.mock('@/api/client', () => ({
  getUserPreferences: vi.fn().mockResolvedValue({ preferences: {} }),
  updateUserPreferences: vi.fn().mockResolvedValue({ preferences: {} }),
}))

import { useAdminTheme, syncAdminThemeFromApi } from './useAdminTheme'
import { DEFAULT_SEED } from '@/utils/admin-tokens'
import { getUserPreferences, updateUserPreferences } from '@/api/client'

const getUserPreferencesMock = vi.mocked(getUserPreferences)
const updateUserPreferencesMock = vi.mocked(updateUserPreferences)

// Mock matchMedia for jsdom/happy-dom
const mockMatchMedia = (matches: boolean) => {
  const listeners = new Set<(e: MediaQueryListEvent) => void>()
  const mql = {
    matches,
    media: '(prefers-color-scheme: dark)',
    addEventListener: (_: string, cb: any) => listeners.add(cb),
    removeEventListener: (_: string, cb: any) => listeners.delete(cb),
    dispatchEvent: () => true,
  }
  vi.stubGlobal('matchMedia', vi.fn().mockReturnValue(mql))
  return { mql, listeners }
}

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
  document.documentElement.removeAttribute('data-admin-theme')
  // Clear any inline admin vars
  for (const name of ['admin-bg', 'admin-fg', 'admin-accent']) {
    document.documentElement.style.removeProperty(`--${name}`)
  }
  // The composable is a module-level singleton — refs persist across
  // tests. Reset to defaults before each test so previous state can't
  // leak.
  mockMatchMedia(false)
  useAdminTheme().resetToDefaults()
  // resetToDefaults' setters trigger the API-save watcher, which queues
  // a setTimeout. Drop it so it doesn't fire when a test later advances
  // timers and pollute updateUserPreferencesMock.
  vi.clearAllTimers()
  getUserPreferencesMock.mockReset().mockResolvedValue({ preferences: {} })
  updateUserPreferencesMock.mockReset().mockResolvedValue({ preferences: {} })
})

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

describe('useAdminTheme', () => {
  it('defaults to seed=DEFAULT_SEED, mode=auto when no preferences saved', () => {
    mockMatchMedia(false)
    const { seed, mode } = useAdminTheme()
    expect(seed.value).toBe(DEFAULT_SEED)
    expect(mode.value).toBe('auto')
  })

  it('resolvedMode follows matchMedia when mode is auto', () => {
    mockMatchMedia(true)  // OS prefers dark
    const { mode, resolvedMode } = useAdminTheme()
    mode.value = 'auto'
    expect(resolvedMode.value).toBe('dark')
  })

  it('resolvedMode === mode when mode is explicit light/dark', () => {
    mockMatchMedia(true)  // OS prefers dark, but user overrides
    const { mode, resolvedMode } = useAdminTheme()
    mode.value = 'light'
    expect(resolvedMode.value).toBe('light')
    mode.value = 'dark'
    expect(resolvedMode.value).toBe('dark')
  })

  it('setMode("dark") sets data-admin-theme="dark" on html', () => {
    mockMatchMedia(false)
    const { setMode } = useAdminTheme()
    setMode('dark')
    expect(document.documentElement.getAttribute('data-admin-theme')).toBe('dark')
  })

  it('setMode("light") sets data-admin-theme="light" on html', () => {
    mockMatchMedia(true)
    const { setMode } = useAdminTheme()
    setMode('light')
    expect(document.documentElement.getAttribute('data-admin-theme')).toBe('light')
  })

  it('setSeed("#a04848") sets the --admin-accent CSS variable on :root', () => {
    mockMatchMedia(false)
    const { setSeed } = useAdminTheme()
    setSeed('#a04848')
    const accent = document.documentElement.style.getPropertyValue('--admin-accent')
    expect(accent).toBeTruthy()
    // The generator may transform the seed slightly — just check it's been set
    expect(accent.length).toBeGreaterThan(0)
  })

  it('setSeed rejects invalid hex without crashing', () => {
    mockMatchMedia(false)
    const { setSeed, seed } = useAdminTheme()
    setSeed('not-a-hex')
    // Should keep previous seed value (or default)
    expect(seed.value).not.toBe('not-a-hex')
  })

  it('resetToDefaults clears overrides and restores DEFAULT_SEED + auto', () => {
    mockMatchMedia(false)
    const { setSeed, setMode, resetToDefaults, seed, mode } = useAdminTheme()
    setSeed('#a04848')
    setMode('dark')
    resetToDefaults()
    expect(seed.value).toBe(DEFAULT_SEED)
    expect(mode.value).toBe('auto')
  })

  it('matchMedia listener re-runs resolution on OS preference change', () => {
    const { mql, listeners } = mockMatchMedia(false)
    const { mode, resolvedMode } = useAdminTheme()
    mode.value = 'auto'
    expect(resolvedMode.value).toBe('light')

    // Simulate OS flipping to dark
    mql.matches = true
    listeners.forEach(cb => cb({ matches: true } as MediaQueryListEvent))

    expect(resolvedMode.value).toBe('dark')
  })
})

describe('useAdminTheme — backend persistence', () => {
  it('queues a debounced API save when the user changes a preference', () => {
    mockMatchMedia(false)
    const { setSeed } = useAdminTheme()
    setSeed('#a04848')

    // Before the debounce timer fires, nothing has been sent.
    expect(updateUserPreferencesMock).not.toHaveBeenCalled()
    vi.advanceTimersByTime(500)
    expect(updateUserPreferencesMock).toHaveBeenCalledTimes(1)
    expect(updateUserPreferencesMock.mock.calls[0]![0]).toMatchObject({
      'admin-theme-seed': '#a04848',
    })
  })

  it('batches multiple rapid changes into one API write', () => {
    mockMatchMedia(false)
    const { setSeed, setMode } = useAdminTheme()
    setSeed('#a04848')
    setMode('dark')
    setSeed('#888888')

    vi.advanceTimersByTime(500)
    expect(updateUserPreferencesMock).toHaveBeenCalledTimes(1)
    const payload = updateUserPreferencesMock.mock.calls[0]![0]
    // The batch reads from localStorage at write time, so the latest
    // value of each key wins.
    expect(payload['admin-theme-seed']).toBe('#888888')
    expect(payload['admin-theme-mode']).toBe('dark')
  })

  it('syncAdminThemeFromApi applies remote values to state + localStorage', async () => {
    mockMatchMedia(false)
    getUserPreferencesMock.mockResolvedValueOnce({
      preferences: {
        'admin-theme-seed': '#cc6600',
        'admin-theme-mode': 'dark',
        'admin-bg-preset': 'paper',
      },
    })
    const { seed, mode, bgPreset } = useAdminTheme()
    await syncAdminThemeFromApi()
    expect(seed.value).toBe('#cc6600')
    expect(mode.value).toBe('dark')
    expect(bgPreset.value).toBe('paper')
    expect(localStorage.getItem('admin-theme-seed')).toBe('#cc6600')
    expect(localStorage.getItem('admin-theme-mode')).toBe('dark')
    expect(localStorage.getItem('admin-bg-preset')).toBe('paper')
  })

  it('syncAdminThemeFromApi does NOT re-write the values it just applied back to the API', async () => {
    mockMatchMedia(false)
    getUserPreferencesMock.mockResolvedValueOnce({
      preferences: { 'admin-theme-seed': '#cc6600' },
    })
    useAdminTheme()
    await syncAdminThemeFromApi()
    vi.advanceTimersByTime(500)
    expect(updateUserPreferencesMock).not.toHaveBeenCalled()
  })

  it('syncAdminThemeFromApi silently no-ops when the API call rejects (no user / 401)', async () => {
    mockMatchMedia(false)
    getUserPreferencesMock.mockRejectedValueOnce(new Error('401'))
    const { seed } = useAdminTheme()
    const before = seed.value
    await expect(syncAdminThemeFromApi()).resolves.toBeUndefined()
    expect(seed.value).toBe(before)
  })

  it('syncAdminThemeFromApi ignores invalid hex values from the API', async () => {
    mockMatchMedia(false)
    getUserPreferencesMock.mockResolvedValueOnce({
      preferences: { 'admin-theme-seed': 'not-a-hex' },
    })
    const { seed } = useAdminTheme()
    const before = seed.value
    await syncAdminThemeFromApi()
    expect(seed.value).toBe(before)
  })
})
