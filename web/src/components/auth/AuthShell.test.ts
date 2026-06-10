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

  it('skips token injection when tokens are empty', async () => {
    mount(AuthShell, { props: { cardStyle: 'glass-default', tokens: '', effect: null } })
    await flushPromises()
    expect(document.getElementById('sakka-auth-tokens')).toBeNull()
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
