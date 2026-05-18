import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { useEditorTheme } from './useEditorTheme'
import { useAdminTheme } from './useAdminTheme'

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
  vi.stubGlobal('localStorage', makeLocalStorageMock())
  document.documentElement.removeAttribute('data-admin-theme')
})

afterEach(() => {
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
