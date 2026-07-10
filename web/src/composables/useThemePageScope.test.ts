import { describe, it, expect, vi, beforeEach } from 'vitest'

const putThemeBackground = vi.fn<(theme: string, value: unknown, scope: string) => Promise<unknown>>(
  async () => ({ saved: true, scope: 'default' }),
)
const getThemeBackground = vi.fn<() => Promise<{ value: unknown; override: unknown }>>(
  async () => ({ value: null, override: null }),
)
vi.mock('@/api/client', () => ({
  getThemeConfig: vi.fn(async () => null),
  setThemeConfig: vi.fn(async () => ({})),
  getThemeBackground: (...a: unknown[]) => Reflect.apply(getThemeBackground, null, a),
  putThemeBackground: (...a: unknown[]) => Reflect.apply(putThemeBackground, null, a),
  getThemeDecoration: vi.fn(async () => ({ value: null, override: null })),
  putThemeDecoration: vi.fn(async () => ({})),
}))

import { useThemePageScope, DEFAULT_BACKDROP } from './useThemePageScope'

beforeEach(() => {
  putThemeBackground.mockClear()
  getThemeBackground.mockReset()
  getThemeBackground.mockResolvedValue({ value: null, override: null })
})

describe('useThemePageScope backdrop', () => {
  it('saving with effect "none" keeps a stored backdrop (used to wipe it with {})', async () => {
    // Regression: the save path sent {} whenever the effect was 'none' - and
    // since the backdrop lives in the same blob, saving any background edit
    // silently destroyed a configured backdrop.
    getThemeBackground.mockResolvedValue({
      value: {
        effect: 'none',
        backdrop: { ...DEFAULT_BACKDROP, image: 'summer.png', mode: 'parallax' },
      },
      override: null,
    })
    const ps = useThemePageScope('vanilla-base')
    await ps.loadForScope('default')

    expect(ps.backdrop.value?.image).toBe('summer.png')
    ps.backdrop.value = { ...ps.backdrop.value!, height: '70vh' } // any edit
    await ps.saveForScope('default')

    expect(putThemeBackground).toHaveBeenCalledTimes(1)
    const payload = putThemeBackground.mock.calls[0]![1] as Record<string, unknown>
    expect(payload.backdrop).toMatchObject({ image: 'summer.png', height: '70vh', mode: 'parallax' })
    expect(payload.effect).toBeUndefined() // effect 'none' still omits the effect fields
  })

  it('clearing both the effect and the backdrop sends the empty blob', async () => {
    getThemeBackground.mockResolvedValue({
      value: { effect: 'none', backdrop: { ...DEFAULT_BACKDROP, image: 'x.png' } },
      override: null,
    })
    const ps = useThemePageScope('vanilla-base')
    await ps.loadForScope('default')

    ps.backdrop.value = null
    await ps.saveForScope('default')

    expect(putThemeBackground.mock.calls[0]![1]).toEqual({})
  })

  it('an invisible backdrop is treated as not configured on save', async () => {
    getThemeBackground.mockResolvedValue({ value: { effect: 'none' }, override: null })
    const ps = useThemePageScope('vanilla-base')
    await ps.loadForScope('default')

    ps.backdrop.value = { ...DEFAULT_BACKDROP, image: 'x.png', visible: false }
    await ps.saveForScope('default')

    expect(putThemeBackground.mock.calls[0]![1]).toEqual({})
  })
})
