// @vitest-environment happy-dom
import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'

// Mock the card-style applicator so we can assert it is invoked + cleaned up,
// without running its real DOM/style injection.
const destroySpy = vi.fn()
const applyCardStyleMock = vi.fn(() => ({ destroy: destroySpy }))
vi.mock('sakka-cards', () => ({
  applyCardStyle: (...args: unknown[]) => Reflect.apply(applyCardStyleMock, null, args),
}))

// Avoid the real canvas/effect path (no WebGL in happy-dom).
vi.mock('@/composables/useThemeEffect', () => ({
  VALID_EFFECTS: ['starfield', 'lava'],
  startThemeEffect: vi.fn(() => ({ destroy: vi.fn(), start: vi.fn() })),
}))

import AuthShell from './AuthShell.vue'

const TOKENS = ':root{--accent:#3b82f6;--bg:#fff}'

beforeEach(() => {
  applyCardStyleMock.mockClear()
  destroySpy.mockClear()
  document.getElementById('sakka-auth-tokens')?.remove()
  document.documentElement.removeAttribute('data-theme')
  // happy-dom ships no localStorage; install a fresh in-memory stub each test
  // so the component's stored-reader-choice path is exercisable + isolated.
  const store = new Map<string, string>()
  Object.defineProperty(window, 'localStorage', {
    configurable: true,
    value: {
      getItem: (k: string) => store.get(k) ?? null,
      setItem: (k: string, v: string) => { store.set(k, String(v)) },
      removeItem: (k: string) => { store.delete(k) },
      clear: () => { store.clear() },
      key: () => null,
      get length() { return store.size },
    },
  })
})

describe('AuthShell', () => {
  it('injects theme tokens into <head> and applies the card style', async () => {
    const w = mount(AuthShell, {
      props: { cardStyle: 'solid-mondrian', tokens: TOKENS, effect: null },
      slots: { default: '<button class="btn btn-primary">Go</button>' },
    })
    await flushPromises()

    const styleEl = document.getElementById('sakka-auth-tokens')
    expect(styleEl, 'token <style> must be injected').not.toBeNull()
    expect(styleEl!.textContent).toContain('--accent:#3b82f6')

    expect(applyCardStyleMock).toHaveBeenCalledWith('solid-mondrian', expect.anything())
    // Slotted content renders inside the card.
    expect(w.find('.auth-card .btn-primary').exists()).toBe(true)
  })

  it('tears down injected tokens + card instance on unmount', async () => {
    const w = mount(AuthShell, {
      props: { cardStyle: 'glass-default', tokens: TOKENS, effect: null },
    })
    await flushPromises()
    expect(document.getElementById('sakka-auth-tokens')).not.toBeNull()

    w.unmount()
    expect(document.getElementById('sakka-auth-tokens'), 'token style removed on unmount').toBeNull()
    expect(destroySpy).toHaveBeenCalled()
  })

  it('injects readable fallback tokens when tokens are empty (never a pitch-black void)', async () => {
    // Regression: before the async getLoginTheme() resolves (or if it fails),
    // props.tokens is empty. Previously nothing was injected, so `.auth-page`
    // fell back to #0a0a0a with an invisible card — pitch black. Now a readable
    // default with a dark block (keyed to match the real tokens) is injected.
    mount(AuthShell, { props: { cardStyle: 'glass-default', tokens: '', effect: null } })
    await flushPromises()
    const styleEl = document.getElementById('sakka-auth-tokens')
    expect(styleEl, 'a fallback token block must be injected').not.toBeNull()
    expect(styleEl!.textContent).toContain('--bg:')
    expect(styleEl!.textContent).toContain('[data-theme="dark"]')
  })

  it('activates dark mode by setting data-theme=dark from a stored reader choice', async () => {
    // The theme ships a `[data-theme="dark"]` palette; the pre-auth page has no
    // signed-in user, so we honour the reader's stored choice to activate it —
    // a dark login in dark mode, not the always-light `:root`.
    window.localStorage.setItem('theme', 'dark')
    const w = mount(AuthShell, { props: { cardStyle: 'glass-default', tokens: '', effect: null } })
    await flushPromises()
    expect(document.documentElement.getAttribute('data-theme')).toBe('dark')

    // Restored on unmount (there was no prior data-theme on <html>).
    w.unmount()
    expect(document.documentElement.getAttribute('data-theme')).toBeNull()
  })

  it('falls back to the OS prefers-color-scheme when no reader choice is stored', async () => {
    const orig = window.matchMedia
    window.matchMedia = vi.fn().mockReturnValue({
      matches: true, addEventListener: vi.fn(), removeEventListener: vi.fn(),
    }) as unknown as typeof window.matchMedia
    try {
      const w = mount(AuthShell, { props: { cardStyle: 'glass-default', tokens: '', effect: null } })
      await flushPromises()
      expect(document.documentElement.getAttribute('data-theme')).toBe('dark')
      w.unmount()
    } finally {
      window.matchMedia = orig
    }
  })

  it('re-applies the card style when the resolved style arrives after fetch', async () => {
    const w = mount(AuthShell, {
      props: { cardStyle: 'glass-default', tokens: '', effect: null },
    })
    await flushPromises()
    applyCardStyleMock.mockClear()
    destroySpy.mockClear()

    await w.setProps({ cardStyle: 'sketch-pappi' })
    await flushPromises()

    expect(destroySpy).toHaveBeenCalled() // old instance torn down
    expect(applyCardStyleMock).toHaveBeenCalledWith('sketch-pappi', expect.anything())
  })
})
