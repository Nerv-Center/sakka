// web/src/composables/useAdminTheme.test.ts
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { useAdminTheme } from './useAdminTheme'
import { DEFAULT_SEED } from '@/utils/admin-tokens'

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
  vi.stubGlobal('localStorage', makeLocalStorageMock())
  document.documentElement.removeAttribute('data-admin-theme')
  // Clear any inline admin vars
  for (const name of ['admin-bg', 'admin-fg', 'admin-accent']) {
    document.documentElement.style.removeProperty(`--${name}`)
  }
})

afterEach(() => {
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
