import { describe, it, expect } from 'vitest'

describe('useBreakpoint', () => {
  it('module exports useBreakpoint function', async () => {
    const mod = await import('./useBreakpoint')
    expect(typeof mod.useBreakpoint).toBe('function')
  })
})
