// web/src/composables/useAdminTheme.test.ts
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'

// Mock the API client BEFORE importing the composable so the module-level
// watcher (which calls updateUserPreferences on every change) doesn't hit
// the real network in tests.
vi.mock('@/api/client', () => ({
  getUserPreferences: vi.fn().mockResolvedValue({ preferences: {} }),
  patchUserSettings: vi.fn().mockResolvedValue({ values: {}, restart_required: [] }),
}))

import { useAdminTheme, syncAdminThemeFromApi } from './useAdminTheme'
import { ADMIN_TOKEN_NAMES, BG_PRESETS, DEFAULT_SEED, type AdminPalette } from '@/utils/admin-tokens'
import { contrastRatio } from '@/utils/admin-palette'
import { badgeContrastFailures } from '@/utils/badge-test-fixtures'
import { getUserPreferences, patchUserSettings } from '@/api/client'

const getUserPreferencesMock = vi.mocked(getUserPreferences)
const patchUserSettingsMock = vi.mocked(patchUserSettings)

// Mock matchMedia for jsdom/happy-dom
const mockMatchMedia = (matches: boolean) => {
  const listeners = new Set<(e: MediaQueryListEvent) => void>()
  const mql = {
    matches,
    media: '(prefers-color-scheme: dark)',
    addEventListener: (_: string, cb: (event: MediaQueryListEvent) => void) => listeners.add(cb),
    removeEventListener: (_: string, cb: (event: MediaQueryListEvent) => void) => listeners.delete(cb),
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

beforeEach(async () => {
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
  getUserPreferencesMock.mockReset().mockResolvedValue({ preferences: {} })
  patchUserSettingsMock.mockReset().mockResolvedValue({ values: {}, restart_required: [] })
  const reset = useAdminTheme().resetToDefaults()
  await vi.advanceTimersByTimeAsync(500)
  await reset
  patchUserSettingsMock.mockClear()
})

afterEach(async () => {
  await vi.runOnlyPendingTimersAsync()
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

  it('sets the document colour scheme to the chosen mode, so native controls follow it', () => {
    mockMatchMedia(true)
    const { setMode } = useAdminTheme()
    setMode('dark')
    expect(document.documentElement.style.getPropertyValue('color-scheme')).toBe('dark')
    setMode('light')
    expect(document.documentElement.style.getPropertyValue('color-scheme')).toBe('light')
  })

  it('sets the tag kind colour variables for the resolved mode', () => {
    mockMatchMedia(false)
    const { setMode, setContrast } = useAdminTheme()
    const style = document.documentElement.style
    setMode('dark')
    expect(style.getPropertyValue('--kind-blue-fill')).toBe('#144278')
    expect(style.getPropertyValue('--kind-blue-ink')).toBe('#c9e0ff')
    expect(style.getPropertyValue('--kind-teal-line')).toBe('#3caeae')
    setMode('light')
    expect(style.getPropertyValue('--kind-blue-fill')).toBe('#dfedff')
    expect(style.getPropertyValue('--kind-grey-ink')).toBe('#4b483c')
    // High contrast replaces the admin palette, not the kind colours.
    setContrast('high')
    expect(style.getPropertyValue('--kind-teal-line')).toBe('#008383')
  })

  it('sets the document colour scheme from the OS in auto mode', () => {
    mockMatchMedia(true)
    const { mode } = useAdminTheme()
    expect(mode.value).toBe('auto')
    expect(document.documentElement.style.getPropertyValue('color-scheme')).toBe('dark')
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
    const log = vi.spyOn(console, 'warn').mockImplementation(() => {})
    try {
      mockMatchMedia(false)
      const { setSeed, seed } = useAdminTheme()
      setSeed('not-a-hex')
      // Should keep previous seed value (or default)
      expect(seed.value).not.toBe('not-a-hex')
      expect(log.mock.calls).toEqual([["[useAdminTheme] invalid hex \"not-a-hex\", ignoring"]])
    } finally {
      log.mockRestore()
    }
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

  it.each(['paper', 'slate', 'white', 'sepia'] as const)('dark tint stands out from the %s background preset surface', (preset) => {
    const { setMode, setBgPreset } = useAdminTheme()
    setMode('dark')
    setBgPreset(preset)
    const style = document.documentElement.style
    const surface = style.getPropertyValue('--admin-surface')
    const tint = style.getPropertyValue('--admin-accent-soft')
    expect(surface).toBe(BG_PRESETS[preset]!.dark.surface)
    expect(contrastRatio(tint, surface)).toBeGreaterThanOrEqual(1.3)
    expect(contrastRatio(style.getPropertyValue('--admin-accent'), tint)).toBeGreaterThanOrEqual(3)
  })

  it.each(['paper', 'slate', 'white', 'sepia'] as const)('control border keeps 3:1 on the %s background preset in dark mode', (preset) => {
    const { setMode, setBgPreset } = useAdminTheme()
    setMode('dark')
    setBgPreset(preset)
    const controlBorder = document.documentElement.style.getPropertyValue('--admin-control-border')
    const { bg, surface } = BG_PRESETS[preset]!.dark
    for (const under of [bg, surface]) {
      expect(contrastRatio(controlBorder, under)).toBeGreaterThanOrEqual(3)
    }
  })

  /** The palette applyPalette wrote to the document. */
  function appliedPalette(): AdminPalette {
    const style = document.documentElement.style
    return Object.fromEntries(ADMIN_TOKEN_NAMES.map(name => [name, style.getPropertyValue(`--${name}`)])) as AdminPalette
  }

  it.each((['paper', 'slate', 'white', 'sepia'] as const).flatMap(preset => (['light', 'dark'] as const).map(mode => [preset, mode] as const)))(
    'badge, chip and status text keep 4.5:1 on the %s background preset in %s mode', (preset, mode) => {
      const { setMode, setBgPreset } = useAdminTheme()
      setMode(mode)
      setBgPreset(preset)
      expect(badgeContrastFailures(appliedPalette(), 4.5)).toEqual([])
    })

  it.each(['light', 'dark'] as const)('badge, chip and status text keep 7:1 in high contrast %s mode', (mode) => {
    const { setMode, setContrast } = useAdminTheme()
    setMode(mode)
    setContrast('high')
    expect(badgeContrastFailures(appliedPalette(), 7)).toEqual([])
  })

  it('control border is the preset border in light mode', () => {
    const { setMode, setBgPreset } = useAdminTheme()
    setMode('light')
    setBgPreset('sepia')
    expect(document.documentElement.style.getPropertyValue('--admin-control-border')).toBe(BG_PRESETS.sepia!.light.border)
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
  it('persists one complete reset batch and waits for it', async () => {
    const reset = useAdminTheme().resetToDefaults()
    await vi.advanceTimersByTimeAsync(500)
    await reset

    expect(patchUserSettingsMock).toHaveBeenCalledTimes(1)
    expect(patchUserSettingsMock).toHaveBeenCalledWith({
      'admin-theme-seed': DEFAULT_SEED,
      'admin-theme-mode': 'auto',
      'admin-rail-style': 'dark',
      'admin-font-display': 'serif',
      'admin-bg-preset': 'auto',
      'admin-reduce-motion': 'auto',
      'admin-contrast': 'normal',
      'admin-focus-ring': 'default',
    })
  })

  it('queues a debounced API save when the user changes a preference', () => {
    mockMatchMedia(false)
    const { setSeed } = useAdminTheme()
    setSeed('#a04848')

    // Before the debounce timer fires, nothing has been sent.
    expect(patchUserSettingsMock).not.toHaveBeenCalled()
    vi.advanceTimersByTime(500)
    expect(patchUserSettingsMock).toHaveBeenCalledTimes(1)
    expect(patchUserSettingsMock.mock.calls[0]![0]).toEqual({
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
    expect(patchUserSettingsMock).toHaveBeenCalledTimes(1)
    const payload = patchUserSettingsMock.mock.calls[0]![0]
    // The batch reads from localStorage at write time, so the latest
    // value of each key wins.
    expect(payload['admin-theme-seed']).toBe('#888888')
    expect(payload['admin-theme-mode']).toBe('dark')
  })

  it('rolls back an immediate theme change when its PATCH fails', async () => {
    const log = vi.spyOn(console, 'warn').mockImplementation(() => {})
    const failure = new Error('offline')
    try {
      patchUserSettingsMock.mockRejectedValueOnce(failure)
      const { mode, setMode } = useAdminTheme()
      const saved = setMode('dark')
      const rejection = expect(saved).rejects.toThrow('offline')
      expect(mode.value).toBe('dark')
      expect(document.documentElement.getAttribute('data-admin-theme')).toBe('dark')

      await vi.advanceTimersByTimeAsync(500)
      await rejection
      expect(mode.value).toBe('auto')
      expect(localStorage.getItem('admin-theme-mode')).toBe('auto')
      expect(log.mock.calls).toEqual([["[useAdminTheme] failed to save preference:", failure]])
    } finally {
      log.mockRestore()
    }
  })

  it('rolls a failed rapid same-key batch back to the confirmed theme', async () => {
    const log = vi.spyOn(console, 'warn').mockImplementation(() => {})
    const failure = new Error('offline')
    try {
      patchUserSettingsMock.mockRejectedValueOnce(failure)
      const { mode, setMode } = useAdminTheme()
      const first = setMode('dark')
      const second = setMode('light')
      const firstResult = expect(first).rejects.toThrow('offline')
      const secondResult = expect(second).rejects.toThrow('offline')

      await vi.advanceTimersByTimeAsync(500)
      await firstResult
      await secondResult
      expect(mode.value).toBe('auto')
      expect(localStorage.getItem('admin-theme-mode')).toBe('auto')
      expect(log.mock.calls).toEqual([["[useAdminTheme] failed to save preference:", failure]])
    } finally {
      log.mockRestore()
    }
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
    expect(patchUserSettingsMock).not.toHaveBeenCalled()
  })

  it('does not replace a newer pending theme edit with a stale sync response', async () => {
    getUserPreferencesMock.mockResolvedValueOnce({
      preferences: { 'admin-theme-mode': 'light' },
    })
    const { mode, setMode } = useAdminTheme()
    const saved = setMode('dark')

    await syncAdminThemeFromApi()
    expect(mode.value).toBe('dark')
    await vi.advanceTimersByTimeAsync(500)
    await saved
  })

  it('does not apply a stale theme GET after the newer write has completed', async () => {
    let resolveGet!: (value: { preferences: Record<string, string> }) => void
    getUserPreferencesMock.mockReturnValueOnce(new Promise(r => { resolveGet = r }))
    const { mode, setMode } = useAdminTheme()
    const loading = syncAdminThemeFromApi()
    const saved = setMode('dark')
    await vi.advanceTimersByTimeAsync(500)
    await saved

    resolveGet({ preferences: { 'admin-theme-mode': 'light', 'admin-bg-preset': 'paper' } })
    await loading
    expect(mode.value).toBe('dark')
    expect(useAdminTheme().bgPreset.value).toBe('paper')
    expect(localStorage.getItem('admin-theme-mode')).toBe('dark')
  })

  it('keeps a live seed preview when a stale GET resolves and saves only on release', async () => {
    let resolveGet!: (value: { preferences: Record<string, string> }) => void
    getUserPreferencesMock.mockReturnValueOnce(new Promise(r => { resolveGet = r }))
    const { seed, previewSeed, setSeed } = useAdminTheme()
    const loading = syncAdminThemeFromApi()

    previewSeed('#123456')
    expect(seed.value).toBe('#123456')
    expect(patchUserSettingsMock).not.toHaveBeenCalled()

    resolveGet({ preferences: { 'admin-theme-seed': '#cc6600' } })
    await loading
    expect(seed.value).toBe('#123456')
    expect(patchUserSettingsMock).not.toHaveBeenCalled()

    const saved = setSeed('#123456')!
    await vi.advanceTimersByTimeAsync(500)
    await saved
    expect(patchUserSettingsMock).toHaveBeenCalledTimes(1)
    expect(patchUserSettingsMock).toHaveBeenCalledWith({ 'admin-theme-seed': '#123456' })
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
